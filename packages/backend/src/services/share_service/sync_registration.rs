//! Starting and resuming the background sync tasks for a Space.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

use super::access::is_share_still_authorized;
use super::mirror_sync::sync_read_mirror_once;
use futures_util::StreamExt;
use iroh_docs::api::DocsApi;
use iroh_docs::store::Query;

use crate::AppState;
use crate::api_types::SyncPhase;
use crate::domain::sync_reducer::SyncEvent;
use crate::fs::watcher_config::WatcherRuntimeConfig;
use crate::store::event_emitter::emit_one_best_effort;
use crate::store::event_emitter::sync_event;
use crate::sync::ReadSyncManager;

/// Rebuild [`BlobShareIndex`](crate::blob_auth::BlobShareIndex) from the
/// persisted doc manifests.
///
/// Runs at startup before the router accepts connections so blob
/// authorization never sees an empty index. Any read failure aborts startup:
/// an incomplete index would deny legitimate fetches. Removed Spaces are
/// skipped: removal drops their index entries and they must not be rebuilt.
pub async fn rebuild_blob_share_index(
    docs: &DocsApi,
    index: &crate::blob_auth::BlobShareIndex,
    removed_share_ids: &BTreeSet<String>,
) -> anyhow::Result<usize> {
    let mut total = 0usize;
    let mut list = docs.list().await?;
    while let Some(item) = list.next().await {
        let (doc_id, _capability) = item?;
        if removed_share_ids.contains(&doc_id.to_string()) {
            continue;
        }
        let Some(doc) = docs.open(doc_id).await? else {
            continue;
        };
        let mut hashes = Vec::new();
        let mut rejected_keys = 0usize;
        let stream = doc.get_many(Query::single_latest_per_key()).await?;
        tokio::pin!(stream);
        while let Some(entry) = stream.next().await {
            let entry = entry?;
            rejected_keys += usize::from(crate::sync::wire_path::is_rejected_wire_key(entry.key()));
            hashes.push(entry.content_hash());
        }
        if rejected_keys > 0 {
            // Startup audit: count only — rejected keys are recorded as
            // conflicts on the next sync, never deleted, and every previously
            // replicated file stays in place.
            tracing::warn!(
                share_id = %doc_id,
                rejected_keys,
                "file: keys rejected by the canonical wire grammar"
            );
        }
        total += hashes.len();
        index.replace_share(&doc_id.to_string(), &hashes).await;
    }
    Ok(total)
}

/// Re-register live doc sync for every locally known space that is not
/// removed.
///
/// The iroh-docs live engine tracks syncing spaces in memory only: ticket
/// issuance (`doc.share()`) and join redemption (`doc.start_sync()`) register
/// a space in the current process. Re-registering each space from `docs.list()`
/// keeps incoming sync requests for shares created or joined before the
/// restart acceptable, so incremental updates and tombstones keep replicating.
/// Removed Spaces are skipped (SPACE-004): a removed Space must not resume.
pub async fn resume_local_doc_syncs(docs: &DocsApi, removed_share_ids: &BTreeSet<String>) {
    let mut list = match docs.list().await {
        Ok(list) => list,
        Err(err) => {
            tracing::error!(error = %err, "failed to list docs for sync resume");
            return;
        }
    };
    while let Some(item) = list.next().await {
        let (doc_id, _capability) = match item {
            Ok(item) => item,
            Err(err) => {
                tracing::warn!(error = %err, "failed to list doc for sync resume");
                continue;
            }
        };
        if removed_share_ids.contains(&doc_id.to_string()) {
            continue;
        }
        let doc = match docs.open(doc_id).await {
            Ok(Some(doc)) => doc,
            Ok(None) => continue,
            Err(err) => {
                tracing::warn!(share_id = %doc_id, error = %err, "failed to open doc for sync resume");
                continue;
            }
        };
        if let Err(err) = doc.start_sync(Vec::new()).await {
            tracing::warn!(share_id = %doc_id, error = %err, "failed to re-register doc sync");
        }
    }
}

/// Start a background read-sync task that periodically mirrors remote doc
/// changes to the local filesystem.
pub async fn start_read_sync_background(
    state: Arc<AppState>,
    doc_id: crate::domain::space::SpaceId,
    root_path: PathBuf,
) {
    let share_id = doc_id.to_string();

    // Best-effort: ReadSyncStarted is non-critical lifecycle observability
    // inside a non-failing background starter (`-> ()`); a transient SQLite
    // error must not abort read-sync registration or startup restoration.
    emit_one_best_effort(
        &state.ticket_store,
        sync_event(
            &share_id,
            SyncEvent::ReadSyncStarted {
                share_id: share_id.clone(),
                root_path: root_path.to_string_lossy().into_owned(),
            },
        ),
    )
    .await;

    state
        .read_sync
        .set_progress(
            &share_id,
            SyncPhase::Queued,
            0,
            None,
            "Read mirror sync queued".to_string(),
        )
        .await;

    let task_state = state.clone();
    state
        .read_sync
        .start_or_replace(doc_id, async move {
            let mut ticker = ReadSyncManager::sync_interval(task_state.config.sync_loop_interval);
            let mut auth_cache = None;
            loop {
                ticker.tick().await;

                // Defence-in-depth: re-evaluate Cedar policies for this share
                // before each sync cycle. If all entitlements are denied, stop.
                if !is_share_still_authorized(&task_state, &share_id, &mut auth_cache).await {
                    tracing::info!(share_id, "sync loop self-stopped: authorization denied");
                    task_state
                        .read_sync
                        .set_error(
                            &share_id,
                            "authorization denied — entitlement expired".to_string(),
                        )
                        .await;
                    break;
                }

                if let Err(err) =
                    sync_read_mirror_once(&task_state, doc_id, root_path.clone()).await
                {
                    task_state
                        .read_sync
                        .set_error(&share_id, format!("sync failed: {}", err))
                        .await;
                }
            }
        })
        .await;
}

/// Start bidirectional sync for a directory: watcher (local→doc) + read-sync
/// (doc→local). Used by both `share_create` and write-capable `share_join`.
pub async fn start_bidirectional_sync(
    state: Arc<AppState>,
    doc_id: crate::domain::space::SpaceId,
    root_path: PathBuf,
    label: &str,
) {
    let share_id = doc_id.to_string();

    if let Err(err) = state
        .mirror_state
        .upsert_read_mirror_root(&share_id, &root_path.to_string_lossy())
        .await
    {
        tracing::error!(label, error = %err, "failed to persist read mirror root");
    }

    let watcher_startup = match state
        .watchers
        .start_watcher(doc_id, root_path.clone())
        .await
    {
        Ok(startup) => startup,
        Err(err) => {
            let message = format!("watcher failed to start: {err}");
            tracing::error!(label, "{message}");
            state.read_sync.set_error(&share_id, message).await;
            return;
        }
    };

    // Best-effort: WatcherStarted is non-critical lifecycle observability
    // inside a non-failing startup path (`-> ()`); a transient SQLite error
    // must not abort watcher registration or read-sync startup.
    emit_one_best_effort(
        &state.ticket_store,
        sync_event(
            &share_id,
            SyncEvent::WatcherStarted {
                share_id: share_id.clone(),
                root_path: root_path.to_string_lossy().into_owned(),
            },
        ),
    )
    .await;

    let initial_scan_timeout = WatcherRuntimeConfig::from_env().initial_scan_timeout;
    if let Err(err) = watcher_startup
        .wait_initial_scan(initial_scan_timeout)
        .await
    {
        let message = format!("watcher initial scan failed: {err}");
        tracing::error!(label, "{message}");
        state.read_sync.set_error(&share_id, message).await;
        return;
    }

    // A root this process cannot write to publishes only: the watcher keeps
    // pushing local changes into the doc, and remote content is never applied
    // back into it (specs/watcher-behavior.md § "Read-Only Source Roots").
    if !crate::fs::is_writable_root(&root_path) {
        tracing::info!(
            label,
            share_id,
            root_path = %root_path.display(),
            "share root is read-only; publishing only"
        );
        state
            .read_sync
            .set_progress(
                &share_id,
                SyncPhase::Completed,
                0,
                None,
                "Read-only source root: publishing local changes only; remote changes are not applied"
                    .to_string(),
            )
            .await;
        return;
    }

    start_read_sync_background(state.clone(), doc_id, root_path.clone()).await;
}
