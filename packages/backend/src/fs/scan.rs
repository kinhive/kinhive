//! Directory-tree baseline and incremental polling scans for [`super::watcher::WatcherManager`].
//!
//! Owns the two tree-walk passes that reconcile a watched local root into its
//! Space document:
//! - [`full_scan`]: one-shot `walkdir` sweep used to establish the baseline
//!   before OS-native `notify` events take over (and to re-baseline when
//!   `.kinhiveignore` rules change).
//! - [`incremental_scan`]: two-phase polling sweep backed by [`CachedDir`]
//!   per-directory `mtime` caching (Phase 1 enumerates only directories whose
//!   `mtime` changed; Phase 2 stats tracked files via their on-disk path to
//!   catch content-only edits that leave directory `mtime` untouched).
//!
//! Path normalization (`normalize_relative_path_with_names`) and document
//! mutations (`WatcherWriteCtx`, `ingest_file`, `remove_from_doc`) stay in
//! [`super::watcher`] and are imported as `pub(super)` helpers.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use anyhow::Result;
use futures_util::stream::{self, StreamExt};
use iroh_docs::api::DocsApi;

use super::ignore_patterns::IgnoreMatcher;
use super::watcher::{
    FileState, WatcherWriteCtx, ingest_file, normalize_relative_path_with_names, open_doc,
    remove_from_doc, resolve_author,
};
use super::watcher_config::WatcherRuntimeConfig;
use crate::domain::space::SpaceId;
use crate::mirror_state::MirrorStateStore;

/// State cached for one directory between polling iterations.
///
/// Caching this avoids `read_dir` calls on directories whose mtime has not
/// changed since the last scan.  When the mtime matches the cached value we
/// know no direct children were created, deleted, or renamed — so we can skip
/// `read_dir` entirely and just push known sub-directories onto the traversal
/// stack.  File *modifications* do not alter directory mtime (POSIX), so they
/// are detected separately via a per-file stat pass (Phase 2 of
/// [`incremental_scan`]).
pub(super) struct CachedDir {
    /// Directory mtime at the time children were last enumerated.
    mtime: SystemTime,
    /// Absolute paths of direct subdirectories from the last `read_dir`.
    child_dirs: Vec<PathBuf>,
    /// Relative paths (from share root) of direct file children from the last
    /// `read_dir`.  Stored so they can be added to `current_files` without
    /// re-reading the directory on unchanged ticks.
    direct_files: Vec<String>,
    /// Sum of bytes for all file-path strings in `direct_files`.
    direct_files_bytes: usize,
    /// True if `direct_files` was pruned to fit within cache limits.
    ///
    /// When a directory has more entries than the configured size limits allow,
    /// the oldest path strings are dropped from `direct_files` before the
    /// entry is stored.  Because the cached list is then incomplete, the mtime
    /// short-circuit must be skipped on the next scan: even if the directory
    /// mtime is unchanged we must call `read_dir` again to rebuild the full
    /// file list, preventing the omitted paths from appearing as false removals
    /// in the Iroh doc.
    is_truncated: bool,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct ScanOutcome {
    pub(super) changed_entries: usize,
}

fn apply_direct_file_cache_limits(
    direct_files: &mut Vec<String>,
    direct_files_bytes: &mut usize,
    cfg: &WatcherRuntimeConfig,
) -> bool {
    if direct_files.len() <= cfg.cache_max_files_per_dir
        && *direct_files_bytes <= cfg.cache_max_path_bytes_per_dir
    {
        return false;
    }

    let mut prune_count = 0_usize;
    while direct_files.len() - prune_count > cfg.cache_max_files_per_dir
        || *direct_files_bytes > cfg.cache_max_path_bytes_per_dir
    {
        if prune_count >= direct_files.len() {
            break;
        }
        *direct_files_bytes = direct_files_bytes.saturating_sub(direct_files[prune_count].len());
        prune_count += 1;
    }

    if prune_count > 0 {
        // Truncated entries never take the mtime short-circuit path,
        // so retaining partial direct-file strings provides no reuse.
        direct_files.clear();
        *direct_files_bytes = 0;
        return true;
    }

    false
}

/// Walk the entire tree once with `walkdir` and sync all changes.
///
/// Used for the initial sweep in the notify path where no `dir_cache` exists
/// yet and a full baseline scan is needed before event-driven updates begin.
pub(super) async fn full_scan(
    docs: &DocsApi,
    doc_id: SpaceId,
    root_path: &Path,
    file_states: &mut HashMap<String, FileState>,
    mirror_state: &MirrorStateStore,
    blob_share_index: &crate::blob_auth::BlobShareIndex,
    ignore: &mut IgnoreMatcher,
) -> Result<()> {
    ignore.refresh(root_path).await;
    let ignore = &*ignore;
    let doc = open_doc(docs, doc_id).await?;
    let author = resolve_author(mirror_state, &doc_id.to_string()).await?;
    let share_id = doc_id.to_string();
    if let Err(err) = mirror_state.prime_name_map_cache(&share_id).await {
        tracing::warn!(doc_id = %doc_id, error = %err, "failed to prime the name map");
    }
    let ctx = WatcherWriteCtx {
        doc: &doc,
        author,
        mirror_state,
        share_id: &share_id,
        blob_share_index,
    };
    let mut current_files: HashSet<String> = HashSet::new();

    for entry in walkdir::WalkDir::new(root_path)
        .follow_links(false)
        .into_iter()
        .filter_entry(|e| {
            !e.file_type().is_dir() || !ignore.excludes_path(e.path(), root_path, true)
        })
        .filter_map(|e| e.ok())
    {
        if !entry.file_type().is_file() {
            continue;
        }

        let full_path = entry.path();
        let Some(rel_path) = normalize_relative_path_with_names(
            full_path,
            root_path,
            Some(mirror_state),
            &share_id,
            ignore,
        ) else {
            continue;
        };

        current_files.insert(rel_path.clone());

        let meta = match tokio::fs::metadata(full_path).await {
            Ok(m) => m,
            Err(_) => continue,
        };
        let size = meta.len();
        let mtime = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);

        let needs_sync = match file_states.get(&rel_path) {
            Some(state) => state.size != size || state.mtime != mtime,
            None => true,
        };

        if needs_sync {
            ingest_file(&ctx, &rel_path, full_path, size, mtime, file_states).await?;
        } else if let Some(state) = file_states.get_mut(&rel_path) {
            state.full_path = full_path.to_path_buf();
        }
    }

    let removed: Vec<String> = file_states
        .keys()
        .filter(|k| !current_files.contains(*k))
        .cloned()
        .collect();

    for rel_path in removed {
        remove_from_doc(&ctx, &rel_path, file_states).await?;
    }

    Ok(())
}

/// Incremental scan of `root_path` with per-directory mtime caching.
///
/// Phase 1 re-reads only directories whose mtime changed; phase 2 stats every
/// tracked file because content writes do not change a directory's mtime.
/// Cost is O(D + F) on a static tree and O(D + k·c) when k directories changed.
///
/// Hazards:
/// - Windows/NTFS and virtualized storage can report coarse timestamps; size
///   checks and periodic polling still converge.
/// - FAT/exFAT and network filesystems may have unreliable mtimes; correctness
///   relies on the phase-2 stat pass at the cost of extra scans.
/// - The directory cache is cleared when ignore rules change.
#[allow(clippy::too_many_arguments)]
pub(super) async fn incremental_scan(
    docs: &DocsApi,
    doc_id: SpaceId,
    root_path: &Path,
    file_states: &mut HashMap<String, FileState>,
    dir_cache: &mut HashMap<PathBuf, CachedDir>,
    cfg: &WatcherRuntimeConfig,
    mirror_state: &MirrorStateStore,
    blob_share_index: &crate::blob_auth::BlobShareIndex,
    ignore: &mut IgnoreMatcher,
) -> Result<ScanOutcome> {
    if ignore.refresh(root_path).await {
        // Cached directory listings were filtered by the previous rules.
        dir_cache.clear();
    }
    let ignore = &*ignore;
    let doc = open_doc(docs, doc_id).await?;
    let author = resolve_author(mirror_state, &doc_id.to_string()).await?;
    let share_id = doc_id.to_string();
    if let Err(err) = mirror_state.prime_name_map_cache(&share_id).await {
        tracing::warn!(doc_id = %doc_id, error = %err, "failed to prime the name map");
    }
    let ctx = WatcherWriteCtx {
        doc: &doc,
        author,
        mirror_state,
        share_id: &share_id,
        blob_share_index,
    };
    let mut current_files: HashSet<String> = HashSet::new();
    let mut visited_dirs: HashSet<PathBuf> = HashSet::new();
    let mut changed_entries = 0_usize;
    let mut cache_limit_warned = false;

    // ── Phase 1: structural scan ─────────────────────────────────────────────
    let mut dir_stack: Vec<PathBuf> = vec![root_path.to_path_buf()];

    while let Some(dir) = dir_stack.pop() {
        visited_dirs.insert(dir.clone());

        let dir_mtime = match tokio::fs::metadata(&dir).await {
            Ok(m) => m.modified().unwrap_or(SystemTime::UNIX_EPOCH),
            Err(_) => {
                // Directory has disappeared; evict from cache.
                dir_cache.remove(&dir);
                continue;
            }
        };

        if let Some(cached) = dir_cache.get(&dir)
            && cached.mtime == dir_mtime
            && !cached.is_truncated
            && cached.direct_files_bytes <= cfg.cache_max_path_bytes_per_dir
        {
            // No direct children added or deleted — skip read_dir.
            current_files.extend(cached.direct_files.iter().cloned());
            for sub in &cached.child_dirs {
                dir_stack.push(sub.clone());
            }
            continue;
        }

        // Directory changed or first visit: enumerate children.
        let mut rd = match tokio::fs::read_dir(&dir).await {
            Ok(rd) => rd,
            Err(e) => {
                tracing::warn!(doc_id = %doc_id, path = %dir.display(), error = %e, "read_dir failed");
                dir_cache.remove(&dir);
                continue;
            }
        };

        let mut child_dirs: Vec<PathBuf> = Vec::new();
        let mut direct_files: Vec<String> = Vec::new();
        let mut direct_files_bytes = 0_usize;

        while let Ok(Some(entry)) = rd.next_entry().await {
            let child_path = entry.path();
            let meta = match entry.metadata().await {
                Ok(m) => m,
                Err(_) => continue,
            };

            if meta.is_dir() {
                if ignore.excludes_path(&child_path, root_path, true) {
                    continue;
                }
                child_dirs.push(child_path.clone());
                dir_stack.push(child_path);
            } else if meta.is_file() {
                let Some(rel_path) = normalize_relative_path_with_names(
                    &child_path,
                    root_path,
                    Some(mirror_state),
                    &share_id,
                    ignore,
                ) else {
                    continue;
                };
                let size = meta.len();
                let mtime = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);

                direct_files.push(rel_path.clone());
                direct_files_bytes += rel_path.len();
                current_files.insert(rel_path.clone());

                let needs_sync = match file_states.get(&rel_path) {
                    Some(s) => s.size != size || s.mtime != mtime,
                    None => true,
                };
                if needs_sync {
                    ingest_file(&ctx, &rel_path, &child_path, size, mtime, file_states).await?;
                    changed_entries += 1;
                } else if let Some(s) = file_states.get_mut(&rel_path) {
                    s.full_path.clone_from(&child_path);
                }
            }
        }

        let is_truncated =
            apply_direct_file_cache_limits(&mut direct_files, &mut direct_files_bytes, cfg);
        if is_truncated && !cache_limit_warned {
            tracing::warn!(
                doc_id = %doc_id,
                "cache limit reached; some directories are too wide for full direct-file caching"
            );
            cache_limit_warned = true;
        }

        dir_cache.insert(
            dir,
            CachedDir {
                mtime: dir_mtime,
                child_dirs,
                direct_files,
                direct_files_bytes,
                is_truncated,
            },
        );
    }

    // Evict cache entries for directories that were unreachable this scan
    // (i.e. deleted directories whose parent was re-read and no longer lists them).
    dir_cache.retain(|p, _| visited_dirs.contains(p));

    // ── Phase 2: modification check ──────────────────────────────────────────
    // Directory mtime is unchanged when only a file's *content* changes.  Stat
    // every file still believed to exist using its tracked on-disk `full_path`
    // (never `root_path.join(rel_path)`, which misses collision-aliased files
    // and directories under DOC-KEY-012) to catch content-only modifications.
    let phase2_paths: Vec<(String, PathBuf)> = current_files
        .iter()
        .map(|rel_path| {
            let full_path = file_states
                .get(rel_path.as_str())
                .map(|s| s.full_path.clone())
                .unwrap_or_else(|| root_path.join(rel_path));
            (rel_path.clone(), full_path)
        })
        .collect();
    let phase2_meta = stream::iter(phase2_paths.into_iter().map(
        |(rel_path, full_path)| async move {
            let meta = tokio::fs::metadata(&full_path).await.ok()?;
            Some((
                rel_path,
                full_path,
                meta.len(),
                meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
            ))
        },
    ))
    .buffer_unordered(cfg.phase2_parallelism)
    .filter_map(async move |item| item)
    .collect::<Vec<_>>()
    .await;

    for (rel_path, full_path, size, mtime) in phase2_meta {
        let Some(state) = file_states.get(rel_path.as_str()) else {
            continue;
        };
        if state.size != size || state.mtime != mtime {
            ingest_file(&ctx, &rel_path, &full_path, size, mtime, file_states).await?;
            changed_entries += 1;
        }
    }

    // ── Remove files no longer present ───────────────────────────────────────
    let removed: Vec<String> = file_states
        .keys()
        .filter(|k| !current_files.contains(*k))
        .cloned()
        .collect();

    for rel_path in removed {
        remove_from_doc(&ctx, &rel_path, file_states).await?;
        changed_entries += 1;
    }

    Ok(ScanOutcome { changed_entries })
}

#[cfg(test)]
mod tests {
    use super::WatcherRuntimeConfig;
    use super::apply_direct_file_cache_limits;
    use tokio::time::Duration;

    fn test_cfg(max_files: usize, max_bytes: usize) -> WatcherRuntimeConfig {
        WatcherRuntimeConfig {
            debounce_ms: 500,
            debounce_max_events: 100,
            poll_min_interval: Duration::from_secs(10),
            poll_max_interval: Duration::from_secs(120),
            poll_backoff_factor: 2,
            cache_max_files_per_dir: max_files,
            cache_max_path_bytes_per_dir: max_bytes,
            phase2_parallelism: 8,
            linux_nice_level: 10,
            force_polling: false,
            initial_scan_timeout: Duration::from_secs(60),
        }
    }

    #[test]
    fn cache_limit_truncation_clears_direct_files_payload() {
        let cfg = test_cfg(2, 1024);
        let mut direct_files = vec![
            "a.txt".to_string(),
            "b.txt".to_string(),
            "c.txt".to_string(),
        ];
        let mut direct_files_bytes = direct_files.iter().map(|p| p.len()).sum::<usize>();

        let is_truncated =
            apply_direct_file_cache_limits(&mut direct_files, &mut direct_files_bytes, &cfg);

        assert!(is_truncated);
        assert!(direct_files.is_empty());
        assert_eq!(direct_files_bytes, 0);
    }

    #[test]
    fn cache_limit_not_reached_keeps_direct_files_payload() {
        let cfg = test_cfg(10, 1024);
        let mut direct_files = vec!["a.txt".to_string(), "b.txt".to_string()];
        let original = direct_files.clone();
        let mut direct_files_bytes = direct_files.iter().map(|p| p.len()).sum::<usize>();
        let original_bytes = direct_files_bytes;

        let is_truncated =
            apply_direct_file_cache_limits(&mut direct_files, &mut direct_files_bytes, &cfg);

        assert!(!is_truncated);
        assert_eq!(direct_files, original);
        assert_eq!(direct_files_bytes, original_bytes);
    }
}
