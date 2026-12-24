use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use anyhow::Result;
use bytes::Bytes;
use iroh_docs::api::DocsApi;
use tokio::sync::Mutex;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use tokio::time::{Duration, Instant, timeout};

use super::ignore_patterns::{IGNORE_FILE_NAME, IgnoreMatcher};
use super::notify_adapter;
use super::scan::{CachedDir, full_scan, incremental_scan};
use super::watcher_config::WatcherRuntimeConfig;
use crate::backoff::{JITTER_RATIO, Jitter, jittered, seed_from_key};
use crate::domain::space::SpaceId;
use crate::mirror_state::{MirrorStateStore, PathKind};
use iroh_docs::store::Query;

// ── per-space author resolution ───────────────────────────────────────────────

/// Resolve the AuthorId for a space from the `space_authors` table.
///
/// Every space must have a per-space author stored in `MirrorStateStore`.
pub(super) async fn resolve_author(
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

pub(super) struct FileState {
    pub(super) size: u64,
    pub(super) mtime: SystemTime,
    pub(super) full_path: PathBuf,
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

/// Delay before the next poll scan of an idle Space.
///
/// The base grows by `poll_backoff_factor` and is capped at `poll_max_interval`;
/// the cap applies to the base, so the draw may reach the cap plus its
/// [`JITTER_RATIO`] and never falls below `poll_min_interval`. Watchers of
/// different Spaces then idle out of phase instead of scanning in the same tick.
fn next_poll_delay(current: Duration, cfg: &WatcherRuntimeConfig, jitter: &mut Jitter) -> Duration {
    let factor = cfg.poll_backoff_factor as f64;
    let scaled = Duration::from_secs_f64((current.as_secs_f64() * factor).max(1.0));
    let capped = scaled.min(cfg.poll_max_interval);
    jittered(capped, cfg.poll_min_interval, JITTER_RATIO, jitter.sample())
}

/// Delay before the next poll scan.
///
/// A detected change schedules the next scan at `poll_min_interval` exactly: the
/// reset is what keeps an active Space responsive, so it takes no draw and
/// jitter can never delay the post-change scan past the minimum.
fn next_delay_after_scan(
    changed: bool,
    current: Duration,
    cfg: &WatcherRuntimeConfig,
    jitter: &mut Jitter,
) -> Duration {
    if changed {
        cfg.poll_min_interval
    } else {
        next_poll_delay(current, cfg, jitter)
    }
}

fn set_low_priority_for_polling(doc_id: SpaceId, nice_level: i32) {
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
pub(crate) fn normalize_relative_path_with_names(
    full_path: &Path,
    root_path: &Path,
    mirror_state: Option<&MirrorStateStore>,
    share_id: &str,
    ignore: &IgnoreMatcher,
) -> Option<String> {
    // A name that is not valid UTF-8 cannot be published: it exists only on a
    // byte-name filesystem, and neither the JSON API nor the text selection file
    // can address it. Reported here, where the name is still known, rather than
    // letting it disappear into a grammar rejection.
    if let Ok(relative) = full_path.strip_prefix(root_path)
        && relative
            .iter()
            .any(|component| component.to_str().is_none())
    {
        watcher_warn_global!(
            path = %full_path.display(),
            "not publishing a file whose name is not valid UTF-8"
        );
        return None;
    }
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
    Some(String::from_utf8(wire_bytes).expect("the wire grammar accepts only valid UTF-8"))
}

pub(super) async fn open_doc(docs: &DocsApi, doc_id: SpaceId) -> Result<iroh_docs::api::Doc> {
    docs.open(crate::doc_keys::namespace_from_space_id(doc_id))
        .await?
        .ok_or_else(|| anyhow::anyhow!("Doc {} not found", doc_id))
}

// ── document write helpers ────────────────────────────────────────────────────

/// Shared context threaded through watcher write helpers to avoid excessive
/// argument counts.
pub(super) struct WatcherWriteCtx<'a> {
    pub(super) doc: &'a iroh_docs::api::Doc,
    pub(super) author: iroh_docs::AuthorId,
    pub(super) mirror_state: &'a MirrorStateStore,
    pub(super) share_id: &'a str,
    pub(super) blob_share_index: &'a crate::blob_auth::BlobShareIndex,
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
pub(super) async fn ingest_file(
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
pub(super) async fn remove_from_doc(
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
    watchers: Arc<Mutex<HashMap<SpaceId, Vec<JoinHandle<()>>>>>,
}

struct AbortOnDrop(tokio::task::AbortHandle);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// What one rescan of a watched root ended with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RescanOutcome {
    /// The root matched what was already published.
    Idle,
    /// Changes were published.
    Changed,
    /// Some paths could not be read; the watcher rescans without an event.
    Incomplete,
    /// The Space is gone; the watcher ends.
    Stopped,
}

/// Device and inode of the directory at `root`: a remount or a replaced
/// directory changes it, and the OS watch keeps pointing at the old one.
pub(crate) fn root_identity(root: &Path) -> Option<(u64, u64)> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let metadata = std::fs::metadata(root).ok()?;
        Some((metadata.dev(), metadata.ino()))
    }
    #[cfg(not(unix))]
    {
        std::fs::metadata(root).ok().map(|_| (0, 0))
    }
}

/// Runs `rescan` once, then again after every burst of filesystem events under
/// `root`; polls when OS-native watching is unavailable and retries on its own
/// after a failed or incomplete pass.
async fn rescan_loop<F, Fut>(
    doc_id: SpaceId,
    root: PathBuf,
    cfg: WatcherRuntimeConfig,
    rescan: F,
    initial_scan: oneshot::Sender<Result<(), String>>,
) where
    F: Fn() -> Fut + Send + 'static,
    Fut: Future<Output = Result<RescanOutcome>> + Send,
{
    let mut readiness = Some(initial_scan);
    let mut jitter = Jitter::for_task(seed_from_key(&doc_id.to_string()));
    let mut delay = cfg.poll_min_interval;
    loop {
        // Armed before the scan, so a change made during it still wakes the loop.
        let armed_root = root_identity(&root);
        let mut events = if cfg.force_polling {
            None
        } else {
            match notify_adapter::start_debounced_watcher(
                root.clone(),
                cfg.debounce_ms,
                cfg.debounce_max_events,
            ) {
                Ok((rx, handle)) => Some((rx, AbortOnDrop(handle.abort_handle()))),
                Err(err) => {
                    watcher_warn!(doc_id, error = %err, "notify unavailable; polling the root");
                    None
                }
            }
        };
        loop {
            let result = rescan().await;
            if let Some(tx) = readiness.take() {
                let _ = tx.send(match &result {
                    Ok(_) => Ok(()),
                    Err(err) => Err(format!("{err:#}")),
                });
            }
            let retry = match &result {
                Ok(RescanOutcome::Stopped) => return,
                Ok(RescanOutcome::Changed) => {
                    delay = cfg.poll_min_interval;
                    false
                }
                Ok(RescanOutcome::Idle) => {
                    delay = if events.is_some() {
                        cfg.poll_min_interval
                    } else {
                        next_poll_delay(delay, &cfg, &mut jitter)
                    };
                    false
                }
                Ok(RescanOutcome::Incomplete) => {
                    delay = next_poll_delay(delay, &cfg, &mut jitter);
                    true
                }
                Err(err) => {
                    watcher_warn!(doc_id, error = %format!("{err:#}"), "root rescan failed");
                    delay = next_poll_delay(delay, &cfg, &mut jitter);
                    true
                }
            };
            if result.is_err() {
                tokio::time::sleep(delay).await;
                break;
            }
            if root_identity(&root) != armed_root {
                break;
            }
            let Some((rx, _)) = events.as_mut() else {
                tokio::time::sleep(delay).await;
                continue;
            };
            let event = if retry {
                timeout(delay, rx.recv()).await.ok()
            } else {
                Some(rx.recv().await)
            };
            if matches!(event, Some(None)) {
                tokio::time::sleep(delay).await;
                break;
            }
            while rx.try_recv().is_ok() {}
        }
    }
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

    /// Returns `true` if a watcher is currently running for the given Space.
    pub async fn has_watcher(&self, doc_id: &SpaceId) -> bool {
        let mut watchers = self.watchers.lock().await;
        Self::prune_finished(&mut watchers, doc_id);
        watchers.contains_key(doc_id)
    }

    /// Drop an entry whose tasks have all exited (an ingest task can return early),
    /// so a dead watcher does not block a restart.
    fn prune_finished(watchers: &mut HashMap<SpaceId, Vec<JoinHandle<()>>>, doc_id: &SpaceId) {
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
        doc_id: SpaceId,
        root_path: PathBuf,
    ) -> Result<WatcherStartup> {
        self.start_watcher_with_config(doc_id, root_path, WatcherRuntimeConfig::from_env())
            .await
    }

    async fn start_watcher_with_config(
        &self,
        doc_id: SpaceId,
        root_path: PathBuf,
        cfg: WatcherRuntimeConfig,
    ) -> Result<WatcherStartup> {
        let mut watchers = self.watchers.lock().await;
        Self::prune_finished(&mut watchers, &doc_id);
        if watchers.contains_key(&doc_id) {
            return Ok(WatcherStartup::ready());
        }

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
                let debounce_guard = AbortOnDrop(debounce_handle.abort_handle());

                let ingest_handle = tokio::spawn(async move {
                    let _debounce_guard = debounce_guard;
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
                        // A directory event covers a subtree the event stream
                        // cannot describe: `notify` emits one event for the
                        // directory and nothing for the files already inside it,
                        // and installing a watch on a new directory does not
                        // enumerate what is already there. Only a tree walk
                        // recovers those files.
                        if change.is_dir {
                            if let Err(e) = full_scan(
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
                                watcher_warn!(doc_id, error = %e, "re-scan after a directory event failed");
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
                    let mut jitter = Jitter::for_task(seed_from_key(&doc_id.to_string()));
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
                                next_delay = next_delay_after_scan(
                                    outcome.changed_entries > 0,
                                    next_delay,
                                    &poll_cfg,
                                    &mut jitter,
                                );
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

    /// Watch `root` for a Space whose publisher takes the whole tree at once:
    /// `rescan` runs immediately and after every debounced burst of changes.
    /// No-ops if a watcher for `doc_id` is already running.
    ///
    /// The root is never created: a missing one may be an unmounted disk.
    pub(crate) async fn start_rescan_watcher<F, Fut>(
        &self,
        doc_id: SpaceId,
        root: PathBuf,
        cfg: WatcherRuntimeConfig,
        rescan: F,
    ) -> WatcherStartup
    where
        F: Fn() -> Fut + Send + 'static,
        Fut: Future<Output = Result<RescanOutcome>> + Send + 'static,
    {
        let mut watchers = self.watchers.lock().await;
        Self::prune_finished(&mut watchers, &doc_id);
        if watchers.contains_key(&doc_id) {
            return WatcherStartup::ready();
        }
        let (tx, initial_scan) = oneshot::channel();
        let handle = tokio::spawn(rescan_loop(doc_id, root, cfg, rescan, tx));
        watchers.insert(doc_id, vec![handle]);
        watcher_log!(doc_id, "started rescan watcher");
        WatcherStartup { initial_scan }
    }

    /// Abort the watcher for `doc_id`.
    pub async fn stop_watcher(&self, doc_id: &SpaceId) {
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
        let drained: Vec<(SpaceId, Vec<JoinHandle<()>>)> = {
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

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::IgnoreMatcher;
    use super::normalize_relative_path;
    use super::{JITTER_RATIO, Jitter, WatcherRuntimeConfig, next_delay_after_scan};

    fn poll_config() -> WatcherRuntimeConfig {
        WatcherRuntimeConfig {
            debounce_ms: 500,
            debounce_max_events: 100,
            poll_min_interval: Duration::from_secs(10),
            poll_max_interval: Duration::from_secs(120),
            poll_backoff_factor: 2,
            cache_max_files_per_dir: 1_000,
            cache_max_path_bytes_per_dir: 4 * 1024,
            phase2_parallelism: 8,
            linux_nice_level: 10,
            force_polling: false,
            initial_scan_timeout: Duration::from_secs(60),
        }
    }

    /// A detected change returns to the minimum with no draw, however many draws
    /// the stream has served, so jitter never delays the post-change scan.
    ///
    /// Spec: specs/watcher-behavior.md § "OS-Native Watching with Polling Fallback" (WATCH-012)
    #[test]
    fn a_detected_change_schedules_the_next_scan_at_the_poll_minimum() {
        let cfg = poll_config();
        let mut jitter = Jitter::from_seed(11);
        for _ in 0..16 {
            let delay = next_delay_after_scan(true, cfg.poll_max_interval, &cfg, &mut jitter);
            assert_eq!(
                delay, cfg.poll_min_interval,
                "a detected change must not keep any jitter"
            );
            assert!(
                delay <= cfg.poll_min_interval,
                "jitter must not push the post-change scan past the minimum"
            );
        }
    }

    /// An idle Space backs off and every drawn delay stays inside
    /// `[poll_min_interval, poll_max_interval · (1 + JITTER_RATIO)]`.
    ///
    /// Spec: specs/watcher-behavior.md § "OS-Native Watching with Polling Fallback" (WATCH-012)
    #[test]
    fn the_poll_backoff_stays_inside_the_jitter_band() {
        let cfg = poll_config();
        let mut jitter = Jitter::from_seed(11);
        let ceiling = cfg.poll_max_interval.mul_f64(1.0 + JITTER_RATIO);
        let mut current = cfg.poll_min_interval;

        for _ in 0..24 {
            current = next_delay_after_scan(false, current, &cfg, &mut jitter);
            assert!(
                current >= cfg.poll_min_interval,
                "an idle scan never waits less than the minimum, got {current:?}"
            );
            assert!(
                current <= ceiling,
                "a capped base may only draw up to the cap plus the ratio, got {current:?}"
            );
        }
        assert!(
            current > cfg.poll_min_interval,
            "an idle Space still backs off, got {current:?}"
        );
    }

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

    struct WatcherTestHarness {
        _dir: tempfile::TempDir,
        root: std::path::PathBuf,
        docs: iroh_docs::protocol::Docs,
        docs_api: std::sync::Arc<iroh_docs::api::DocsApi>,
        mirror_state: std::sync::Arc<crate::mirror_state::MirrorStateStore>,
        endpoint: iroh::Endpoint,
        manager: super::WatcherManager,
    }

    impl WatcherTestHarness {
        async fn new() -> Self {
            let dir = tempfile::tempdir().expect("tempdir");
            let root = dir.path().join("share");
            std::fs::create_dir_all(&root).expect("create share root");
            let mirror_state = std::sync::Arc::new(
                crate::mirror_state::MirrorStateStore::load(
                    dir.path().join("mirror_state.sqlite3"),
                )
                .await
                .expect("mirror state"),
            );
            let endpoint = iroh::Endpoint::builder(iroh::endpoint::presets::N0)
                .relay_mode(iroh::RelayMode::Disabled)
                .bind()
                .await
                .expect("endpoint");
            let blobs = iroh_blobs::store::mem::MemStore::new();
            let gossip = iroh_gossip::net::Gossip::builder().spawn(endpoint.clone());
            let docs = iroh_docs::protocol::Docs::memory()
                .spawn(endpoint.clone(), blobs.into(), gossip)
                .await
                .expect("docs");
            let docs_api = std::sync::Arc::new(docs.api().clone());
            let manager = super::WatcherManager::new(
                docs_api.clone(),
                mirror_state.clone(),
                crate::blob_auth::BlobShareIndex::new(),
            );
            Self {
                _dir: dir,
                root,
                docs,
                docs_api,
                mirror_state,
                endpoint,
                manager,
            }
        }

        async fn wait_handles_finished(&self, doc_id: &crate::domain::space::SpaceId) {
            tokio::time::timeout(std::time::Duration::from_secs(2), async {
                loop {
                    let all_finished = {
                        let watchers = self.manager.watchers.lock().await;
                        watchers.get(doc_id).is_some_and(|handles| {
                            handles.iter().all(tokio::task::JoinHandle::is_finished)
                        })
                    };
                    if all_finished {
                        break;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
                }
            })
            .await
            .expect("debounce and ingest handles should both finish once ingest exits");
        }

        async fn shutdown(self) {
            self.manager.stop_all().await;
            drop(self.docs_api);
            drop(self.docs);
            self.endpoint.close().await;
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn notify_debounce_handle_is_aborted_when_open_doc_fails() {
        let harness = WatcherTestHarness::new().await;
        let doc_id = crate::domain::space::SpaceId::from_bytes([0x11; 32]);
        let cfg = super::WatcherRuntimeConfig {
            force_polling: false,
            ..super::WatcherRuntimeConfig::from_env()
        };

        let startup = harness
            .manager
            .start_watcher_with_config(doc_id, harness.root.clone(), cfg)
            .await
            .expect("start watcher");
        assert!(
            harness
                .manager
                .watchers
                .lock()
                .await
                .get(&doc_id)
                .is_some_and(|handles| handles.len() == 2),
            "notify watcher should register [debounce_handle, ingest_handle]"
        );

        assert!(
            startup
                .wait_initial_scan(std::time::Duration::from_secs(5))
                .await
                .is_err(),
            "initial scan should fail when doc is missing"
        );

        harness.wait_handles_finished(&doc_id).await;
        assert!(!harness.manager.has_watcher(&doc_id).await);

        harness.shutdown().await;
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn notify_debounce_handle_is_aborted_when_resolve_author_fails_and_allows_restart() {
        let harness = WatcherTestHarness::new().await;
        let doc = harness.docs_api.create().await.expect("create doc");
        let doc_id = crate::doc_keys::space_id_from_namespace(doc.id());
        let cfg = super::WatcherRuntimeConfig {
            force_polling: false,
            ..super::WatcherRuntimeConfig::from_env()
        };

        let startup = harness
            .manager
            .start_watcher_with_config(doc_id, harness.root.clone(), cfg.clone())
            .await
            .expect("start watcher");
        assert!(
            harness
                .manager
                .watchers
                .lock()
                .await
                .get(&doc_id)
                .is_some_and(|handles| handles.len() == 2),
            "notify watcher should register [debounce_handle, ingest_handle]"
        );

        assert!(
            startup
                .wait_initial_scan(std::time::Duration::from_secs(5))
                .await
                .is_err(),
            "initial scan should fail when space author is missing"
        );

        harness.wait_handles_finished(&doc_id).await;
        assert!(!harness.manager.has_watcher(&doc_id).await);

        let author = harness
            .docs_api
            .author_create()
            .await
            .expect("create author");
        harness
            .mirror_state
            .upsert_space_author(&doc_id.to_string(), &author.to_string())
            .await
            .expect("upsert author");

        let restart = harness
            .manager
            .start_watcher_with_config(doc_id, harness.root.clone(), cfg)
            .await
            .expect("restart watcher");
        restart
            .wait_initial_scan(std::time::Duration::from_secs(5))
            .await
            .expect("restarted watcher initial scan should succeed");
        assert!(harness.manager.has_watcher(&doc_id).await);

        drop(doc);
        harness.shutdown().await;
    }
}
