use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use anyhow::Result;
use bytes::Bytes;
use futures_util::stream::{self, StreamExt};
use iroh_docs::{NamespaceId, api::DocsApi};
use tokio::sync::Mutex;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use tokio::time::{Duration, Instant, timeout};

use super::ignore_patterns::{IGNORE_FILE_NAME, IgnoreMatcher};
use super::notify_adapter;
use super::watcher_config::WatcherRuntimeConfig;
use crate::mirror_state::{MirrorStateStore, PathKind};
use iroh_docs::store::Query;

// ── per-space author resolution ───────────────────────────────────────────────

/// Resolve the AuthorId for a space from the `space_authors` table.
///
/// Every space must have a per-space author stored in `MirrorStateStore`.
async fn resolve_author(
    mirror_state: &MirrorStateStore,
    share_id: &str,
) -> Result<iroh_docs::AuthorId> {
    let author_str = mirror_state
        .get_space_author(share_id)
        .await?
        .ok_or_else(|| anyhow::anyhow!("no per-space author found for space {share_id}"))?;
    author_str
        .parse::<iroh_docs::AuthorId>()
        .map_err(|e| anyhow::anyhow!("invalid stored AuthorId: {e}"))
}

// ── per-file state ────────────────────────────────────────────────────────────

struct FileState {
    size: u64,
    mtime: SystemTime,
    full_path: PathBuf,
}

// ── per-directory cache (polling path only) ───────────────────────────────────

/// State cached for one directory between polling iterations.
///
/// Caching this avoids `read_dir` calls on directories whose mtime has not
/// changed since the last scan.  When the mtime matches the cached value we
/// know no direct children were created, deleted, or renamed — so we can skip
/// `read_dir` entirely and just push known sub-directories onto the traversal
/// stack.  File *modifications* do not alter directory mtime (POSIX), so they
/// are detected separately via a per-file stat pass (Phase 2 of
/// [`incremental_scan`]).
struct CachedDir {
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

macro_rules! watcher_log {
    ($doc_id:expr, $($arg:tt)*) => {
        tracing::info!(doc_id = %$doc_id, $($arg)*);
    };
}

macro_rules! watcher_log_global {
    ($($arg:tt)*) => {
        tracing::info!($($arg)*);
    };
}

macro_rules! watcher_warn {
    ($doc_id:expr, $($arg:tt)*) => {
        tracing::warn!(doc_id = %$doc_id, $($arg)*);
    };
}

macro_rules! watcher_warn_global {
    ($($arg:tt)*) => {
        tracing::warn!($($arg)*);
    };
}

#[derive(Debug, Clone, Copy)]
struct ScanOutcome {
    changed_entries: usize,
}

fn next_poll_delay(current: Duration, cfg: &WatcherRuntimeConfig) -> Duration {
    let factor = cfg.poll_backoff_factor as f64;
    let scaled = Duration::from_secs_f64((current.as_secs_f64() * factor).max(1.0));
    scaled.min(cfg.poll_max_interval)
}

fn set_low_priority_for_polling(doc_id: NamespaceId, nice_level: i32) {
    #[cfg(target_os = "linux")]
    {
        // Best-effort process niceness reduction for background polling work.
        let rc = unsafe { libc::setpriority(libc::PRIO_PROCESS, 0, nice_level) };
        if rc != 0 {
            watcher_warn!(
                doc_id,
                error = %std::io::Error::last_os_error(),
                "unable to set low-priority niceness"
            );
        }
    }

    #[cfg(not(target_os = "linux"))]
    {
        let _ = (doc_id, nice_level);
    }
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

// ── utilities ─────────────────────────────────────────────────────────────────

#[cfg(test)]
fn normalize_relative_path(full_path: &Path, root_path: &Path) -> Option<String> {
    normalize_relative_path_with_names(full_path, root_path, None, "", &IgnoreMatcher::empty())
}

/// Wire form of a local path: lossless (TB-DOC-KEY v2) and reverse-mapped
/// through the share's name map, so a local edit of a collision alias is
/// emitted under its original key and aliases never echo back as new keys.
/// Reserved local-only names (atomic-write temporaries, name-policy probes)
/// are never published.
fn normalize_relative_path_with_names(
    full_path: &Path,
    root_path: &Path,
    mirror_state: Option<&MirrorStateStore>,
    share_id: &str,
    ignore: &IgnoreMatcher,
) -> Option<String> {
    let wire = crate::sync::wire_path::wire_path_under_root(full_path, root_path)?;
    let name = wire
        .as_bytes()
        .rsplit(|b| *b == b'/')
        .next()
        .unwrap_or(wire.as_bytes());
    if crate::sync::name_policy::is_local_only_name(name) {
        return None;
    }
    if crate::sync::name_policy::is_local_only_root_path(
        std::str::from_utf8(wire.as_bytes()).unwrap_or_default(),
    ) {
        return None;
    }
    if ignore.excludes_wire(wire.as_bytes(), false) {
        return None;
    }
    let wire_bytes = mirror_state
        .and_then(|store| store.reverse_wire_path(share_id, wire.as_bytes()))
        .unwrap_or_else(|| wire.as_bytes().to_vec());
    // Non-UTF-8 keys cannot pass the String-keyed file states and mirror
    // state yet; they are skipped with a warning instead of being aliased
    // onto a lossy key.
    match std::str::from_utf8(&wire_bytes) {
        Ok(rel) => Some(rel.to_string()),
        Err(_) => {
            watcher_warn_global!(
                path = %full_path.display(),
                "skipping non-UTF-8 file name until byte-keyed mirror state lands"
            );
            None
        }
    }
}

async fn open_doc(docs: &DocsApi, doc_id: NamespaceId) -> Result<iroh_docs::api::Doc> {
    docs.open(doc_id)
        .await?
        .ok_or_else(|| anyhow::anyhow!("Doc {} not found", doc_id))
}

// ── document write helpers ────────────────────────────────────────────────────

/// Shared context threaded through watcher write helpers to avoid excessive
/// argument counts.
struct WatcherWriteCtx<'a> {
    doc: &'a iroh_docs::api::Doc,
    author: iroh_docs::AuthorId,
    mirror_state: &'a MirrorStateStore,
    share_id: &'a str,
    blob_share_index: &'a crate::blob_auth::BlobShareIndex,
}

/// Write a file's content and metadata into the Iroh document.
///
/// ## 0-byte files
///
/// iroh-docs rejects empty blobs (`InsertError::EntryIsEmpty`).  For 0-byte
/// files we store a 1-byte null sentinel (`\x00`) in the `file:` entry so
/// the key exists in the document and can be discovered by syncing peers.
/// The companion `meta:file:` entry records the truthful `"size": 0` so
/// reading peers can write an empty file rather than a 1-byte one.
///
/// ### Known limitation
///
/// A genuine 1-byte file whose sole content byte is `\x00` is
/// indistinguishable from a 0-byte sentinel at the protocol level.  The
/// `"size"` field in `meta:file:` breaks the tie on the reader side, so such
/// a file is still downloaded correctly.  A future encoding revision (e.g. a
/// length-prefix or content-type field) could eliminate the ambiguity.
async fn ingest_file(
    ctx: &WatcherWriteCtx<'_>,
    rel_path: &str,
    full_path: &Path,
    size: u64,
    mtime: SystemTime,
    file_states: &mut HashMap<String, FileState>,
) -> Result<()> {
    let raw = match tokio::fs::read(full_path).await {
        Ok(r) => r,
        Err(e) => {
            watcher_warn_global!(path = %full_path.display(), error = %e, "failed to read file");
            return Ok(());
        }
    };

    let content = if raw.is_empty() {
        Bytes::from_static(b"\x00")
    } else {
        Bytes::from(raw)
    };

    let file_key = crate::doc_keys::file_key(rel_path);
    let file_hash = match ctx
        .doc
        .set_bytes(ctx.author, Bytes::from(file_key.into_bytes()), content)
        .await
    {
        Ok(hash) => hash,
        Err(err) => {
            watcher_warn_global!(path = %rel_path, error = %err, "failed to set content");
            return Ok(());
        }
    };

    let mtime_ms = mtime
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;
    let metadata = serde_json::json!({ "size": size, "mtimeMs": mtime_ms }).to_string();
    let meta_key = crate::doc_keys::meta_file_key(rel_path);
    let meta_hash = match ctx
        .doc
        .set_bytes(
            ctx.author,
            Bytes::from(meta_key.into_bytes()),
            Bytes::from(metadata.into_bytes()),
        )
        .await
    {
        Ok(hash) => hash,
        Err(err) => {
            watcher_warn_global!(path = %rel_path, error = %err, "failed to set metadata");
            return Ok(());
        }
    };

    // Newly published blobs must be fetchable without waiting for the next
    // sync cycle to rebuild the share's index entries.
    ctx.blob_share_index
        .register_batch(&[file_hash, meta_hash], ctx.share_id)
        .await;

    file_states.insert(
        rel_path.to_string(),
        FileState {
            size,
            mtime,
            full_path: full_path.to_path_buf(),
        },
    );

    // Update mirror_state so read-sync recognises this as already-applied.
    let file_key = crate::doc_keys::file_key(rel_path);
    if let Ok(Some(entry)) = ctx
        .doc
        .get_one(Query::single_latest_per_key().key_exact(&file_key))
        .await
    {
        let content_hash = entry.content_hash().to_string();
        let revision = entry.timestamp().to_string();
        if let Err(e) = ctx
            .mirror_state
            .upsert_entry(
                ctx.share_id,
                rel_path,
                PathKind::Mirrored,
                Some(&content_hash),
                Some(&revision),
            )
            .await
        {
            watcher_warn_global!(path = %rel_path, error = %e, "failed to update mirror_state");
        }
    }

    Ok(())
}

/// Delete a file's `file:` and `meta:file:` entries from the Iroh document.
/// No-ops if `rel_path` is not currently tracked in `file_states`.
async fn remove_from_doc(
    ctx: &WatcherWriteCtx<'_>,
    rel_path: &str,
    file_states: &mut HashMap<String, FileState>,
) -> Result<()> {
    if !file_states.contains_key(rel_path) {
        return Ok(());
    }
    let file_key = crate::doc_keys::file_key(rel_path);
    let meta_key = crate::doc_keys::meta_file_key(rel_path);
    if let Err(err) = ctx
        .doc
        .del(ctx.author, Bytes::from(file_key.into_bytes()))
        .await
    {
        watcher_warn_global!(path = %rel_path, error = %err, "failed to delete content key");
    }
    if let Err(err) = ctx
        .doc
        .del(ctx.author, Bytes::from(meta_key.into_bytes()))
        .await
    {
        watcher_warn_global!(path = %rel_path, error = %err, "failed to delete metadata key");
    }
    file_states.remove(rel_path);
    if let Err(e) = ctx.mirror_state.delete_entry(ctx.share_id, rel_path).await {
        watcher_warn_global!(path = %rel_path, error = %e, "failed to delete mirror_state");
    }
    watcher_log_global!(path = %rel_path, "removed file from doc");
    Ok(())
}

/// Check `full_path` against the filesystem and either ingest or remove it.
///
/// Used by the notify event-driven path to handle a single debounced change.
async fn ingest_single_path(
    ctx: &WatcherWriteCtx<'_>,
    root_path: &Path,
    full_path: &Path,
    file_states: &mut HashMap<String, FileState>,
    ignore: &IgnoreMatcher,
) -> Result<()> {
    let Some(rel_path) = normalize_relative_path_with_names(
        full_path,
        root_path,
        Some(ctx.mirror_state),
        ctx.share_id,
        ignore,
    ) else {
        return Ok(());
    };
    match tokio::fs::metadata(full_path).await {
        Ok(meta) if meta.is_file() => {
            let size = meta.len();
            let mtime = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            if let Some(state) = file_states.get(&rel_path)
                && state.size == size
                && state.mtime == mtime
            {
                return Ok(()); // unchanged
            }
            ingest_file(ctx, &rel_path, full_path, size, mtime, file_states).await
        }
        // File gone, not a plain file, or unreadable — remove it from the doc.
        _ => remove_from_doc(ctx, &rel_path, file_states).await,
    }
}

// ── WatcherManager ────────────────────────────────────────────────────────────

/// Manages per-doc filesystem watchers.
///
/// Uses OS-native watching via the `notify` crate (primary, 500 ms debounce)
/// with an incremental polling fallback for environments where OS events are
/// unavailable.
///
/// # 0-byte files
///
/// A 0-byte file is stored in the Iroh document with a 1-byte null-byte
/// sentinel value (`\x00`) in its `file:` entry paired with truthful
/// `"size": 0` metadata in `meta:file:`.  Reading peers reconstruct the
/// empty file by checking `meta:file:` size before writing blob content.
///
/// See [`ingest_file`] for the known limitation around 1-byte `\x00` files.
#[derive(Clone)]
pub struct WatcherManager {
    docs: Arc<DocsApi>,
    mirror_state: Arc<MirrorStateStore>,
    blob_share_index: crate::blob_auth::BlobShareIndex,
    watchers: Arc<Mutex<HashMap<NamespaceId, Vec<JoinHandle<()>>>>>,
}

pub struct WatcherStartup {
    initial_scan: oneshot::Receiver<Result<(), String>>,
}

impl WatcherStartup {
    fn ready() -> Self {
        let (tx, rx) = oneshot::channel();
        let _ = tx.send(Ok(()));
        Self { initial_scan: rx }
    }

    pub async fn wait_initial_scan(self, wait_for: Duration) -> Result<()> {
        match timeout(wait_for, self.initial_scan).await {
            Ok(Ok(Ok(()))) => Ok(()),
            Ok(Ok(Err(err))) => anyhow::bail!(err),
            Ok(Err(_)) => {
                anyhow::bail!("watcher initial scan task ended before reporting readiness")
            }
            Err(_) => anyhow::bail!("watcher initial scan timed out after {:?}", wait_for),
        }
    }
}

impl WatcherManager {
    pub fn new(
        docs: Arc<DocsApi>,
        mirror_state: Arc<MirrorStateStore>,
        blob_share_index: crate::blob_auth::BlobShareIndex,
    ) -> Self {
        Self {
            docs,
            mirror_state,
            blob_share_index,
            watchers: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Returns `true` if a watcher is currently running for the given document.
    pub async fn has_watcher(&self, doc_id: &NamespaceId) -> bool {
        let mut watchers = self.watchers.lock().await;
        Self::prune_finished(&mut watchers, doc_id);
        watchers.contains_key(doc_id)
    }

    /// Drop an entry whose tasks have all exited (an ingest task can return early),
    /// so a dead watcher does not block a restart.
    fn prune_finished(
        watchers: &mut HashMap<NamespaceId, Vec<JoinHandle<()>>>,
        doc_id: &NamespaceId,
    ) {
        if watchers
            .get(doc_id)
            .is_some_and(|handles| handles.iter().all(JoinHandle::is_finished))
        {
            watchers.remove(doc_id);
        }
    }

    /// Start a watcher for `doc_id` rooted at `root_path`.
    ///
    /// Prefers OS-native events; falls back to incremental polling if notify
    /// setup fails.  No-ops if a watcher for `doc_id` is already running.
    pub async fn start_watcher(
        &self,
        doc_id: NamespaceId,
        root_path: PathBuf,
    ) -> Result<WatcherStartup> {
        let mut watchers = self.watchers.lock().await;
        Self::prune_finished(&mut watchers, &doc_id);
        if watchers.contains_key(&doc_id) {
            return Ok(WatcherStartup::ready());
        }

        let cfg = WatcherRuntimeConfig::from_env();
        // An existing root is never created: a read-only source answers EEXIST
        // to `mkdir` and the guarantee is that no create is attempted at all.
        if !root_path.is_dir() {
            tokio::fs::create_dir_all(&root_path).await?;
        }

        let docs = self.docs.clone();
        let ms = self.mirror_state.clone();
        let index = self.blob_share_index.clone();
        let (initial_scan_tx, initial_scan_rx) = oneshot::channel();

        let notify_result = if cfg.force_polling {
            Err(anyhow::anyhow!(
                "forced polling via WATCHER_FORCE_POLLING=true"
            ))
        } else {
            notify_adapter::start_debounced_watcher(
                root_path.clone(),
                cfg.debounce_ms,
                cfg.debounce_max_events,
            )
        };

        let handles = match notify_result {
            Ok((mut event_rx, debounce_handle)) => {
                let docs_for_task = docs.clone();
                let root = root_path.clone();
                let ms_for_task = ms.clone();
                let index_for_task = index.clone();
                let readiness = initial_scan_tx;

                let ingest_handle = tokio::spawn(async move {
                    let mut ignore = IgnoreMatcher::load(&root).await;
                    let mut file_states: HashMap<String, FileState> = HashMap::new();

                    // Initial full scan so the doc is current before event-driven mode.
                    let initial_scan_result = full_scan(
                        &docs_for_task,
                        doc_id,
                        &root,
                        &mut file_states,
                        &ms_for_task,
                        &index_for_task,
                        &mut ignore,
                    )
                    .await;
                    if let Err(e) = &initial_scan_result {
                        watcher_warn!(doc_id, error = %e, "initial scan error");
                    }
                    let _ = readiness.send(initial_scan_result.map_err(|err| err.to_string()));

                    let Ok(doc) = open_doc(&docs_for_task, doc_id).await else {
                        return;
                    };
                    let Ok(author) = resolve_author(&ms_for_task, &doc_id.to_string()).await else {
                        return;
                    };

                    let share_id = doc_id.to_string();
                    let ctx = WatcherWriteCtx {
                        doc: &doc,
                        author,
                        mirror_state: &ms_for_task,
                        share_id: &share_id,
                        blob_share_index: &index_for_task,
                    };
                    while let Some(change) = event_rx.recv().await {
                        if change.path == root.join(IGNORE_FILE_NAME) {
                            // Rule changes re-baseline the document: newly
                            // excluded files are tombstoned, newly included
                            // files are ingested.
                            if ignore.refresh(&root).await
                                && let Err(e) = full_scan(
                                    &docs_for_task,
                                    doc_id,
                                    &root,
                                    &mut file_states,
                                    &ms_for_task,
                                    &index_for_task,
                                    &mut ignore,
                                )
                                .await
                            {
                                watcher_warn!(doc_id, error = %e, "re-scan after ignore change failed");
                            }
                            continue;
                        }
                        if matches!(change.kind, notify_adapter::FileChangeKind::Moved)
                            && let Some(from_path) = change.moved_from.as_deref()
                            && let Some(rel_from) = normalize_relative_path_with_names(
                                from_path,
                                &root,
                                Some(ctx.mirror_state),
                                ctx.share_id,
                                &ignore,
                            )
                        {
                            // Best-effort early cleanup for move/rename operations.
                            let _ = remove_from_doc(&ctx, &rel_from, &mut file_states).await;
                        }

                        if let Err(e) =
                            ingest_single_path(&ctx, &root, &change.path, &mut file_states, &ignore)
                                .await
                        {
                            watcher_warn!(doc_id, path = ?change.path, error = %e, "ingest error");
                        }
                    }
                });

                watcher_log!(doc_id, "started notify watcher");
                vec![debounce_handle, ingest_handle]
            }

            Err(notify_err) => {
                watcher_warn!(
                    doc_id,
                    error = %notify_err,
                    "notify unavailable; falling back to incremental polling"
                );
                let poll_cfg = cfg.clone();
                let ms_for_poll = ms.clone();
                let index_for_poll = index.clone();
                let mut readiness = Some(initial_scan_tx);
                let polling_handle = tokio::spawn(async move {
                    set_low_priority_for_polling(doc_id, poll_cfg.linux_nice_level);
                    if let Err(err) = ms_for_poll.prime_name_map_cache(&doc_id.to_string()).await {
                        watcher_warn!(doc_id, error = %err, "failed to prime the name map");
                    }
                    let mut ignore = IgnoreMatcher::load(&root_path).await;
                    let mut file_states: HashMap<String, FileState> = HashMap::new();
                    let mut dir_cache: HashMap<PathBuf, CachedDir> = HashMap::new();
                    let mut next_delay = poll_cfg.poll_min_interval;
                    loop {
                        tokio::time::sleep(next_delay).await;

                        let scan_started = Instant::now();
                        let scan_result = incremental_scan(
                            &docs,
                            doc_id,
                            &root_path,
                            &mut file_states,
                            &mut dir_cache,
                            &poll_cfg,
                            &ms_for_poll,
                            &index_for_poll,
                            &mut ignore,
                        )
                        .await;
                        let elapsed = scan_started.elapsed();
                        if elapsed > next_delay {
                            watcher_warn!(
                                doc_id,
                                elapsed_ms = elapsed.as_millis() as u64,
                                interval_ms = next_delay.as_millis() as u64,
                                "polling scan exceeded current interval; scans remain serialized"
                            );
                        }

                        match scan_result {
                            Ok(outcome) => {
                                if let Some(tx) = readiness.take() {
                                    let _ = tx.send(Ok(()));
                                }
                                next_delay = if outcome.changed_entries > 0 {
                                    poll_cfg.poll_min_interval
                                } else {
                                    next_poll_delay(next_delay, &poll_cfg)
                                };
                                watcher_log!(
                                    doc_id,
                                    scan_duration_ms = elapsed.as_millis() as u64,
                                    changed_entries = outcome.changed_entries,
                                    next_interval_ms = next_delay.as_millis() as u64,
                                    "poll scan complete"
                                );
                            }
                            Err(e) => {
                                if let Some(tx) = readiness.take() {
                                    let _ = tx.send(Err(e.to_string()));
                                }
                                watcher_warn!(doc_id, error = %e, "scan error");
                                next_delay = poll_cfg.poll_min_interval;
                            }
                        }
                    }
                });
                watcher_log!(doc_id, "started polling watcher");
                vec![polling_handle]
            }
        };

        watchers.insert(doc_id, handles);
        Ok(WatcherStartup {
            initial_scan: initial_scan_rx,
        })
    }

    /// Abort the watcher for `doc_id`.
    pub async fn stop_watcher(&self, doc_id: &NamespaceId) {
        let mut watchers = self.watchers.lock().await;
        if let Some(handles) = watchers.remove(doc_id) {
            for handle in handles {
                handle.abort();
            }
            watcher_log!(*doc_id, "stopped watcher");
        }
    }

    /// Abort all active watchers.
    pub async fn stop_all(&self) {
        let drained: Vec<(NamespaceId, Vec<JoinHandle<()>>)> = {
            let mut watchers = self.watchers.lock().await;
            watchers.drain().collect()
        };
        for (_, handles) in &drained {
            for handle in handles {
                handle.abort();
            }
        }
        for (id, handles) in drained {
            for handle in handles {
                if timeout(Duration::from_secs(5), handle).await.is_err() {
                    watcher_warn!(id, "watcher task did not stop within 5s of abort");
                }
            }
            watcher_log!(id, "stopped watcher");
        }
    }

    pub async fn active_watcher_count(&self) -> usize {
        self.watchers.lock().await.len()
    }
}

// ── scan implementations ──────────────────────────────────────────────────────

/// Walk the entire tree once with `walkdir` and sync all changes.
///
/// Used for the initial sweep in the notify path where no `dir_cache` exists
/// yet and a full baseline scan is needed before event-driven updates begin.
async fn full_scan(
    docs: &DocsApi,
    doc_id: NamespaceId,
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
        watcher_warn!(doc_id, error = %err, "failed to prime the name map");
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
async fn incremental_scan(
    docs: &DocsApi,
    doc_id: NamespaceId,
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
        watcher_warn!(doc_id, error = %err, "failed to prime the name map");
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
                watcher_warn!(doc_id, path = %dir.display(), error = %e, "read_dir failed");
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
            watcher_warn!(
                doc_id,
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
    use super::IgnoreMatcher;
    use super::WatcherRuntimeConfig;
    use super::apply_direct_file_cache_limits;
    use super::normalize_relative_path;
    use tokio::time::Duration;

    /// The producer emits the exact local name bytes: `a\b` and `a/b` are
    /// different names and produce different keys, and colon names keep their
    /// colons (`meeting 10:30.txt`).
    ///
    /// Spec: specs/sync-reconciliation.md § "Peer Path Safety" (DOC-KEY-004)
    #[test]
    fn relative_paths_carry_name_bytes_verbatim() {
        let root = std::path::Path::new("/share");

        let backslash = normalize_relative_path(std::path::Path::new("/share/a\\b"), root);
        assert_eq!(backslash.as_deref(), Some("a\\b"));

        let nested = normalize_relative_path(std::path::Path::new("/share/a/b"), root);
        assert_eq!(nested.as_deref(), Some("a/b"));
        assert_ne!(backslash, nested);

        let colon = normalize_relative_path(std::path::Path::new("/share/meeting 10:30.txt"), root);
        assert_eq!(colon.as_deref(), Some("meeting 10:30.txt"));

        // No Unicode normalization: NFD and NFC siblings stay distinct.
        let nfd = normalize_relative_path(std::path::Path::new("/share/cafe\u{301}.txt"), root);
        let nfc = normalize_relative_path(std::path::Path::new("/share/caf\u{e9}.txt"), root);
        assert_ne!(nfd, nfc);

        // Paths outside the root have no relative form.
        assert_eq!(
            normalize_relative_path(std::path::Path::new("/elsewhere/x"), root),
            None
        );
    }

    /// A local edit of a collision alias is emitted under its original key,
    /// never as a new key for the alias name, and reserved local-only names
    /// (write temporaries, policy probes) are never published (AC 9).
    ///
    /// Spec: specs/sync-reconciliation.md § "Peer Path Safety" (DOC-KEY-012)
    #[tokio::test]
    async fn aliased_names_reverse_map_to_their_original_keys() {
        use crate::mirror_state::MirrorStateStore;
        use crate::sync::name_map::CompatEntry;
        use crate::sync::name_policy::NameMappingReason;

        let dir = tempfile::tempdir().expect("tempdir");
        let store = MirrorStateStore::load(dir.path().join("mirror_state.sqlite3"))
            .await
            .expect("store");
        let alias_name = "a\u{F000} (case conflict 1).txt";
        store
            .upsert_name_map(
                "share-1",
                &CompatEntry {
                    wire_path: b"a.txt".to_vec(),
                    local_path: Some(alias_name.as_bytes().to_vec()),
                    reason: NameMappingReason::CaseCollision,
                },
            )
            .await
            .expect("upsert");

        let root = std::path::Path::new("/share");
        assert_eq!(
            super::normalize_relative_path_with_names(
                std::path::Path::new("/share/a\u{F000} (case conflict 1).txt"),
                root,
                Some(&store),
                "share-1",
                &IgnoreMatcher::empty(),
            ),
            Some("a.txt".to_string()),
            "the alias echoes under its original key"
        );
        assert_eq!(
            super::normalize_relative_path_with_names(
                std::path::Path::new("/share/plain.txt"),
                root,
                Some(&store),
                "share-1",
                &IgnoreMatcher::empty(),
            ),
            Some("plain.txt".to_string())
        );
        assert_eq!(
            super::normalize_relative_path_with_names(
                std::path::Path::new("/share/.bl-tmp-1-0"),
                root,
                Some(&store),
                "share-1",
                &IgnoreMatcher::empty(),
            ),
            None,
            "write temporaries are never published"
        );
        assert_eq!(
            super::normalize_relative_path_with_names(
                std::path::Path::new("/share/.bl71-probe-x"),
                root,
                Some(&store),
                "share-1",
                &IgnoreMatcher::empty(),
            ),
            None,
            "policy probes are never published"
        );
    }

    /// Every publish path derives its share-relative key through the shared
    /// path normalization, which consults the `.kinhiveignore` rules; an
    /// excluded path produces no key and never reaches the document or
    /// `mirror_state`.
    ///
    /// Spec: specs/watcher-behavior.md § "Ignore Patterns" [WATCH-002]
    #[tokio::test]
    async fn excluded_paths_yield_no_publish_key() {
        use crate::fs::ignore_patterns::IgnoreRules;
        use crate::mirror_state::MirrorStateStore;

        let dir = tempfile::tempdir().expect("tempdir");
        let store = MirrorStateStore::load(dir.path().join("mirror_state.sqlite3"))
            .await
            .expect("store");
        let matcher = IgnoreMatcher::from_rules(IgnoreRules::parse("*.log\nlogs/\n"));
        let root = std::path::Path::new("/share");
        let key = |path: &str| {
            super::normalize_relative_path_with_names(
                std::path::Path::new(path),
                root,
                Some(&store),
                "share-1",
                &matcher,
            )
        };
        assert_eq!(key("/share/x.log"), None, "excluded file");
        assert_eq!(key("/share/deep/y.log"), None, "excluded nested file");
        assert_eq!(
            key("/share/logs/f.txt"),
            None,
            "file under an excluded directory"
        );
        assert_eq!(key("/share/x.txt"), Some("x.txt".to_string()));
    }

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

    /// A write share that carries a read-mirror selection file does not publish
    /// it; a nested file with the same name is an ordinary file.
    ///
    /// Spec: specs/sync-reconciliation.md § "Peer Path Safety" (DOC-KEY-012)
    #[tokio::test]
    async fn the_selection_file_is_never_published_from_a_share_root() {
        use crate::mirror_state::MirrorStateStore;

        let dir = tempfile::tempdir().expect("tempdir");
        let store = MirrorStateStore::load(dir.path().join("mirror_state.sqlite3"))
            .await
            .expect("store");
        let root = std::path::Path::new("/share");
        let key = |path: &str| {
            super::normalize_relative_path_with_names(
                std::path::Path::new(path),
                root,
                Some(&store),
                "share-1",
                &IgnoreMatcher::empty(),
            )
        };

        assert_eq!(
            key("/share/.kinhive-select"),
            None,
            "the selection file is local policy and is never published"
        );
        assert_eq!(
            key("/share/sub/.kinhive-select"),
            Some("sub/.kinhive-select".to_string()),
            "a nested file with the same name is an ordinary file"
        );
        assert_eq!(
            key("/share/.kinhive-select.bak"),
            Some(".kinhive-select.bak".to_string()),
            "only the exact root name is reserved"
        );
    }
}
