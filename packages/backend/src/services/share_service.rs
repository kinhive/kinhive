//! Share service: business logic for share lifecycle, sync orchestration, and
//! document-reading helpers.
//!
//! Extracted from `handlers/shares.rs`. No HTTP types — accepts `&AppState`
//! and returns domain `Result<T>`.

use std::{
    collections::{BTreeSet, HashMap},
    path::{Path, PathBuf},
    str::FromStr,
    sync::Arc,
    time::Duration,
};

use axum::Json;
use futures_util::StreamExt;
use iroh_blobs::api::Store as BlobsStore;
use iroh_docs::{api::DocsApi, store::Query};

use crate::AppState;
use crate::activity::ActivityEventKind;
use crate::api_types::{
    BulkConflictResolveResponse, ConflictResolveResponse, ConflictResolveStrategy, SyncPhase,
};
use crate::domain::sync_reducer::SyncEvent;
use crate::error::AppError;
use crate::fs::watcher_config::WatcherRuntimeConfig;
use crate::mirror_state::{ConflictKind, PathKind};
use crate::reconciler::{IncomingManifestEntry, ReconcilerConfig};
use crate::store::event_emitter::{emit_one, emit_strict, peer_event, sync_event, ticket_event};
use crate::sync::{FsApplyContent, FsApplyResultKind, FsApplyWork, ReadSyncManager};
use crate::ticket_policy::TicketStatus;
use crate::ticket_store::StoredIssuedTicket;

// ── Doc-reading helpers ──────────────────────────────────────────────────────

/// Low-level metadata helper (used at startup before AppState is built).
///
/// Reads the blob from the local store only: `meta:` entries stage during
/// replica sync on every space, including joined ones
/// (`join_pipeline::joined_space_policy`).
pub async fn read_meta(
    docs: &DocsApi,
    blobs: &BlobsStore,
    doc_id: &crate::domain::space::SpaceId,
    key: &str,
) -> Option<String> {
    let doc = docs
        .open(crate::doc_keys::namespace_from_space_id(*doc_id))
        .await
        .ok()??;
    let entry = doc
        .get_one(Query::single_latest_per_key().key_exact(key))
        .await
        .ok()??;
    let bytes = blobs.get_bytes(entry.content_hash()).await.ok()?;
    String::from_utf8(bytes.to_vec()).ok()
}

pub async fn read_doc_string_key(
    state: &AppState,
    doc_id: &crate::domain::space::SpaceId,
    key: &str,
) -> Option<String> {
    read_meta(&state.docs, &state.blobs, doc_id, key).await
}

/// Map each relative path to its true byte size from `meta:file:` entries.
///
/// The watcher stores a 1-byte `\x00` sentinel for empty files, so the reader
/// uses this size to write a real 0-byte file. A genuine 1-byte `\x00` file is
/// indistinguishable on the wire; the size field disambiguates it.
pub async fn fetch_meta_sizes(
    doc: &iroh_docs::api::Doc,
    blobs: &BlobsStore,
) -> HashMap<String, u64> {
    let mut sizes: HashMap<String, u64> = HashMap::new();
    let meta_query = Query::single_latest_per_key().key_prefix(crate::doc_keys::META_FILE_PREFIX);
    let Ok(stream) = doc.get_many(meta_query).await else {
        return sizes;
    };
    tokio::pin!(stream);
    while let Some(Ok(entry)) = stream.next().await {
        let Some(rel) = crate::doc_keys::meta_file_key_payload(entry.key()) else {
            continue;
        };
        // Only exact UTF-8 payloads can be matched against the String-keyed
        // manifest later; a lossy decode would alias distinct wire paths onto
        // one size entry.
        let Ok(rel) = std::str::from_utf8(rel) else {
            continue;
        };
        if !rel.is_empty()
            && let Ok(raw) = blobs.get_bytes(entry.content_hash()).await
            && let Ok(val) = serde_json::from_slice::<serde_json::Value>(&raw)
            && let Some(sz) = val["size"].as_u64()
        {
            sizes.insert(rel.to_owned(), sz);
        }
    }
    sizes
}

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

// ── Sync orchestration ───────────────────────────────────────────────────────

/// Record a blocked or unmirrorable shared path as an
/// `incoming_shared_path_blocked` conflict. The conflict row carries a
/// truncated lossy rendering of the raw wire path — display only, never used
/// for filesystem work.
async fn record_unsafe_path_conflict(
    state: &AppState,
    share_id: &str,
    rel_raw: &[u8],
    details: &str,
) {
    let shown: String = String::from_utf8_lossy(rel_raw).chars().take(256).collect();
    if let Err(record_err) = state
        .mirror_state
        .record_conflict(
            share_id,
            &shown,
            ConflictKind::IncomingSharedPathBlocked,
            details,
        )
        .await
    {
        tracing::warn!(
            space_id = %share_id,
            error = %record_err,
            "failed to record unsafe-path conflict"
        );
    }
}

/// Perform a single read-mirror sync cycle: fetch the remote manifest,
/// reconcile with local state, and apply filesystem operations.
pub async fn sync_read_mirror_once(
    state: &AppState,
    doc_id: crate::domain::space::SpaceId,
    root_path: PathBuf,
) -> anyhow::Result<()> {
    let share_id = doc_id.to_string();
    if !crate::fs::is_writable_root(&root_path) {
        state
            .read_sync
            .set_progress(
                &share_id,
                SyncPhase::Completed,
                0,
                None,
                "Root is not writable by this process; remote changes are not applied".to_string(),
            )
            .await;
        return Ok(());
    }
    if !root_path.is_dir() {
        tokio::fs::create_dir_all(&root_path).await?;
    }

    // Discover existing untracked local files and mark them as local extras so
    // incoming shared paths can detect collisions correctly.
    state
        .read_sync
        .set_progress_unless_error(
            &share_id,
            SyncPhase::DiscoveringLocalState,
            0,
            None,
            "Scanning local directory for pre-existing files".to_string(),
        )
        .await;
    for entry in walkdir::WalkDir::new(&root_path)
        .follow_links(false)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        if !entry.file_type().is_file() {
            continue;
        }
        let Ok(relative) = entry.path().strip_prefix(&root_path) else {
            continue;
        };
        // Lossless wire form: no backslash rewriting, no U+FFFD substitution —
        // distinct local names must map to distinct mirror entries. Non-UTF-8
        // names cannot pass the String-keyed mirror state yet and are skipped.
        let Some(rel_path) = crate::sync::wire_path::wire_path_string_from_local(relative) else {
            continue;
        };
        if rel_path.is_empty() {
            continue;
        }
        // The selection file is local policy at the mirror root: it is never a
        // mirror entry, so it cannot block an incoming shared path.
        if rel_path == crate::fs::selection::SELECT_FILE_NAME {
            continue;
        }
        if state
            .mirror_state
            .get_entry(&share_id, &rel_path)
            .await?
            .is_none()
        {
            state
                .mirror_state
                .upsert_entry(&share_id, &rel_path, PathKind::LocalExtra, None, None)
                .await?;
        }
    }

    let doc = state
        .docs
        .open(crate::doc_keys::namespace_from_space_id(doc_id))
        .await?
        .ok_or_else(|| anyhow::anyhow!("doc not found: {}", doc_id))?;

    let mut incoming_manifest = Vec::new();
    let mut index_hashes: Vec<iroh_blobs::Hash> = Vec::new();
    state
        .read_sync
        .set_progress_unless_error(
            &share_id,
            SyncPhase::FetchingManifest,
            0,
            None,
            "Reading shared manifest from document".to_string(),
        )
        .await;
    for attempt in 0..state.config.share_manifest_max_attempts {
        incoming_manifest.clear();
        index_hashes.clear();
        // All keys, not just `file:`: the blob auth index must cover the
        // metadata blobs (`meta:name`, `meta:file:*`, …) too — syncing peers
        // auto-download content for every doc entry.
        let query = Query::single_latest_per_key();
        let stream =
            match tokio::time::timeout(state.config.share_manifest_timeout, doc.get_many(query))
                .await
            {
                Ok(Ok(stream)) => stream,
                Ok(Err(err)) => return Err(err),
                Err(_) => {
                    if attempt == state.config.share_manifest_max_attempts - 1 {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(200)).await;
                    continue;
                }
            };
        tokio::pin!(stream);
        let deadline = tokio::time::Instant::now() + state.config.share_manifest_timeout;

        loop {
            let now = tokio::time::Instant::now();
            if now >= deadline {
                break;
            }
            let next_item = tokio::time::timeout(deadline - now, stream.next()).await;
            let maybe = match next_item {
                Ok(value) => value,
                Err(_) => break,
            };
            let Some(entry) = maybe else {
                break;
            };
            let entry = entry?;
            index_hashes.push(entry.content_hash());
            let Some(rel_raw) = crate::doc_keys::file_key_payload(entry.key()) else {
                continue;
            };
            let rel_path = match crate::sync::SafeRelativePath::parse(rel_raw) {
                Ok(rel) => rel,
                Err(err) => {
                    tracing::warn!(
                        space_id = %share_id,
                        key = %String::from_utf8_lossy(entry.key()),
                        error = %err,
                        "ignoring unsafe manifest key"
                    );
                    record_unsafe_path_conflict(
                        state,
                        &share_id,
                        rel_raw,
                        &format!("Ignored unsafe shared path: {err}"),
                    )
                    .await;
                    continue;
                }
            };
            // Non-UTF-8 wire paths are v2-legal but cannot round-trip through
            // the String-keyed manifest and mirror state yet. Skip them with a
            // conflict row instead of aliasing distinct names onto one path.
            let Ok(rel_path) = std::str::from_utf8(rel_path.as_bytes()) else {
                record_unsafe_path_conflict(
                    state,
                    &share_id,
                    rel_raw,
                    "non-UTF-8 shared path cannot be mirrored by this node yet",
                )
                .await;
                continue;
            };
            let rel_path = rel_path.to_string();
            incoming_manifest.push(IncomingManifestEntry {
                relative_path: rel_path,
                content_hash: entry.content_hash().to_string(),
                last_seen_revision: entry.timestamp().to_string(),
            });
        }

        if !incoming_manifest.is_empty() || attempt == state.config.share_manifest_max_attempts - 1
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }

    incoming_manifest.sort_unstable_by(|a, b| a.relative_path.cmp(&b.relative_path));

    // ── Content Provider Registry: register remote peers as providers for manifest hashes ─────
    {
        let content_hashes: Vec<String> = incoming_manifest
            .iter()
            .map(|e| e.content_hash.clone())
            .collect();
        if !content_hashes.is_empty()
            && let Ok(grants) = state
                .ticket_store
                .projected_peer_grants_for_share(&share_id)
                .await
        {
            // A granted peer holds the manifest, not necessarily every blob in
            // it: under selective sync a peer mirrors a subset and answers
            // "I do not have this blob" for the rest. Registration is therefore
            // a candidate set the fetch narrows, not an assertion about who
            // holds what — `fetch_blob_multi_source` falls back to every
            // trusted provider for a hash no provider has served yet.
            for grant in &grants {
                state
                    .content_providers
                    .register_batch(&share_id, &content_hashes, &grant.node_id)
                    .await;
            }
            tracing::debug!(
                space_id = %share_id,
                hash_count = content_hashes.len(),
                provider_count = grants.len(),
                "content_provider_registry: registered candidate providers from manifest"
            );
        }

        // Register blob hashes in the blob auth index for per-blob authorization.
        // Use replace_share to atomically update the index — this evicts stale
        // hashes from files that were deleted since the last sync cycle. Every
        // doc entry's content hash is registered (not just `file:` ones) so
        // share metadata blobs stay grant-gated as well.
        state
            .blob_share_index
            .replace_share(&share_id, &index_hashes)
            .await;
    }

    let tracked_cursor = state
        .mirror_state
        .mirrored_entries_cursor(&share_id, state.config.mirror_cursor_batch_size)?;
    let local_extras: std::collections::HashSet<String> = state
        .mirror_state
        .list_local_extra_paths(&share_id)
        .await?
        .into_iter()
        .collect();

    // The selection is local policy at the mirror root and is re-read every
    // cycle: turning it off re-plans the paths from the document, so no cursor
    // has to be rewound.
    let selection = crate::fs::selection::SelectionMatcher::load(&root_path).await;

    let plan = crate::reconciler::plan_reconciliation_from_cursor_with_config(
        share_id.clone(),
        tracked_cursor,
        incoming_manifest.into_iter(),
        local_extras,
        selection,
        ReconcilerConfig::default(),
    )?;
    let total_items = plan.actions.len() as u64;

    // Build a map of true file sizes from meta:file: entries.
    let meta_sizes = fetch_meta_sizes(&doc, &state.blobs).await;

    // A plan that cannot fit on disk fails here, before the first blob is
    // fetched: one error naming required and available bytes beats one
    // ContentFetchFailed conflict per file with the rest of the plan still
    // attempted. The per-file ENOSPC path stays the backstop for a plan whose
    // sizes are a lower bound.
    crate::sync::disk_space::preflight(
        &plan.actions,
        &meta_sizes,
        &state.data_dir,
        &root_path,
        crate::sync::disk_space::available_bytes,
    )
    .map_err(anyhow::Error::new)?;

    // A cycle that failed keeps its error visible while the next one retries:
    // resetting the phase to `applying-plan` before any work is done would hide
    // the failure behind a cycle that never advances.
    state
        .read_sync
        .set_progress_unless_error(
            &share_id,
            SyncPhase::ApplyingPlan,
            0,
            Some(total_items),
            format!("Applying {} planned filesystem operations", total_items),
        )
        .await;
    emit_sync_progress_updated_if_needed(state, &share_id, 0, Some(total_items)).await;

    let mut fetch_failures: Vec<(String, String)> = Vec::new();
    let mut apply_outcome = crate::sync::ApplyOutcome::default();
    let name_rows = state
        .mirror_state
        .list_name_map(&share_id)
        .await
        .map_err(|e| AppError::internal(format!("failed to load name map: {e}")))?;
    let mut name_index = crate::sync::NameMapIndex::from_rows(name_rows);

    // The batch is bounded by destination bytes as well as by item count: a
    // plan of large files must not accumulate past the configured budget, so it
    // is applied in several passes.
    let byte_budget = state.config.apply_batch_byte_budget;
    let mut apply_batch: Vec<FsApplyWork> = Vec::new();
    let mut batch_bytes: u64 = 0;

    for action in plan.actions {
        let action_rel: Option<&str> = match &action {
            crate::reconciler::ReconciliationAction::Create { relative_path, .. } => {
                Some(relative_path.as_str())
            }
            crate::reconciler::ReconciliationAction::Update { relative_path, .. } => {
                Some(relative_path.as_str())
            }
            crate::reconciler::ReconciliationAction::Rename { to_path, .. } => {
                Some(to_path.as_str())
            }
            crate::reconciler::ReconciliationAction::Delete { .. } => None,
            // Metadata-only actions write no content and touch no file.
            crate::reconciler::ReconciliationAction::MarkAvailable { .. }
            | crate::reconciler::ReconciliationAction::MarkFreed { .. }
            | crate::reconciler::ReconciliationAction::Forget { .. } => None,
        };

        let content = match &action {
            crate::reconciler::ReconciliationAction::Create { content_hash, .. }
            | crate::reconciler::ReconciliationAction::Update {
                new_content_hash: content_hash,
                ..
            }
            | crate::reconciler::ReconciliationAction::Rename { content_hash, .. } => {
                if action_rel.and_then(|r| meta_sizes.get(r)).copied() == Some(0) {
                    Some(FsApplyContent::Empty)
                } else {
                    match crate::sync::multi_source_download::fetch_blob_multi_source(
                        state,
                        &share_id,
                        content_hash,
                    )
                    .await
                    {
                        Ok((blob, _)) => {
                            batch_bytes = batch_bytes.saturating_add(blob.size());
                            Some(FsApplyContent::Blob(Box::new(blob)))
                        }
                        Err(err) => {
                            // One un-fetchable blob must not abandon the rest of
                            // the plan: record it against its path and continue,
                            // so the other files still materialize.
                            let path = action_rel.unwrap_or_default().to_string();
                            let cause = format!("{err:#}");
                            state
                                .mirror_state
                                .record_conflict(
                                    &share_id,
                                    &path,
                                    crate::mirror_state::ConflictKind::ContentFetchFailed,
                                    &cause,
                                )
                                .await?;
                            fetch_failures.push((path, cause));
                            None
                        }
                    }
                }
            }
            crate::reconciler::ReconciliationAction::Delete { .. }
            | crate::reconciler::ReconciliationAction::MarkAvailable { .. }
            | crate::reconciler::ReconciliationAction::MarkFreed { .. }
            | crate::reconciler::ReconciliationAction::Forget { .. } => None,
        };

        match content {
            Some(content) => apply_batch.push(FsApplyWork { action, content }),
            None if action_rel.is_none() => apply_batch.push(FsApplyWork {
                action,
                content: FsApplyContent::None,
            }),
            None => {}
        }

        if batch_bytes >= byte_budget && !apply_batch.is_empty() {
            let policy = state
                .mirror_state
                .local_name_policy_for_root(&share_id, &root_path);
            let outcome = flush_apply_batch(
                &root_path,
                std::mem::take(&mut apply_batch),
                &mut name_index,
                policy,
            )
            .await?;
            apply_outcome.compat_entries.extend(outcome.compat_entries);
            apply_outcome.results.extend(outcome.results);
            batch_bytes = 0;
        }
    }

    if !apply_batch.is_empty() {
        let policy = state
            .mirror_state
            .local_name_policy_for_root(&share_id, &root_path);
        let outcome = flush_apply_batch(
            &root_path,
            std::mem::take(&mut apply_batch),
            &mut name_index,
            policy,
        )
        .await?;
        apply_outcome.compat_entries.extend(outcome.compat_entries);
        apply_outcome.results.extend(outcome.results);
    }

    for entry in &apply_outcome.compat_entries {
        state
            .mirror_state
            .upsert_name_map(&share_id, entry)
            .await
            .map_err(|e| AppError::internal(format!("failed to record name map row: {e}")))?;
        let (kind, message) = match &entry.local_path {
            Some(local) => (
                ActivityEventKind::MaterializedWithAlias,
                format!(
                    "Materialized '{}' as '{}' ({})",
                    entry.wire_display(),
                    crate::sync::LocalNamePolicy::display_local(local),
                    entry.reason.as_str()
                ),
            ),
            None => (
                ActivityEventKind::NameNotMaterialized,
                format!(
                    "Not materialized '{}' ({})",
                    entry.wire_display(),
                    entry.reason.as_str()
                ),
            ),
        };
        state
            .record_activity(kind, message, Some(share_id.clone()), None, None)
            .await;
    }

    // Now process all results asynchronously (DB updates)
    let mut processed: u64 = 0;
    let mut throttle = ReadSyncManager::progress_throttle(state.config.sync_progress_throttle);

    for result in apply_outcome.results {
        match result.kind {
            FsApplyResultKind::Success {
                path_kind,
                content_hash,
                last_seen_revision,
                renamed_from,
            } => {
                if let Some(old_path) = renamed_from
                    && old_path != result.relative_path
                {
                    state
                        .mirror_state
                        .delete_entry(&share_id, &old_path)
                        .await?;
                }
                if let Some(hash) = content_hash
                    && let Some(rev) = last_seen_revision
                {
                    state
                        .mirror_state
                        .upsert_entry(
                            &share_id,
                            &result.relative_path,
                            path_kind,
                            Some(&hash),
                            Some(&rev),
                        )
                        .await?;
                }
            }
            FsApplyResultKind::DeleteSuccess => {
                state
                    .mirror_state
                    .delete_entry(&share_id, &result.relative_path)
                    .await?;
            }
            FsApplyResultKind::ForgetSuccess => {
                state
                    .mirror_state
                    .delete_entry(&share_id, &result.relative_path)
                    .await?;
            }
            FsApplyResultKind::NotMaterialized { message, .. }
            | FsApplyResultKind::Error { message } => {
                state
                    .mirror_state
                    .record_conflict(
                        &share_id,
                        &result.relative_path,
                        crate::mirror_state::ConflictKind::FileSystemApplyError,
                        &message,
                    )
                    .await?;
            }
        }

        processed += 1;
        if throttle.should_emit() {
            state
                .read_sync
                .set_progress(
                    &share_id,
                    SyncPhase::ApplyingPlan,
                    processed,
                    Some(total_items),
                    "Applying mirror updates".to_string(),
                )
                .await;
        }
        emit_sync_progress_updated_if_needed(state, &share_id, processed, Some(total_items)).await;
    }

    for conflict in plan.new_conflicts {
        state
            .mirror_state
            .record_conflict(
                &share_id,
                &conflict.relative_path,
                conflict.kind,
                &conflict.details,
            )
            .await?;
    }

    // A cycle that could not fetch every blob is an error the operator has to
    // see: the files it did apply stay applied, and the phase says why the rest
    // are missing instead of reporting a completed mirror.
    if !fetch_failures.is_empty() {
        let missing = fetch_failures.len();
        let first = &fetch_failures[0];
        state
            .read_sync
            .set_error(
                &share_id,
                format!(
                    "{missing} of {total_items} shared file(s) could not be fetched; \
                     first is '{}': {}",
                    first.0, first.1
                ),
            )
            .await;
        return Ok(());
    }

    state
        .read_sync
        .set_progress(
            &share_id,
            SyncPhase::Completed,
            processed,
            Some(total_items),
            "Mirror sync completed".to_string(),
        )
        .await;
    emit_sync_progress_updated_if_needed(state, &share_id, processed, Some(total_items)).await;

    Ok(())
}

/// Apply one batch on the blocking pool.
///
/// The name index is threaded through every pass of a cycle so an alias
/// created in one batch is visible to the next.
async fn flush_apply_batch(
    root_path: &std::path::Path,
    batch: Vec<FsApplyWork>,
    name_index: &mut crate::sync::NameMapIndex,
    policy: crate::sync::LocalNamePolicy,
) -> anyhow::Result<crate::sync::ApplyOutcome> {
    let root_path = root_path.to_path_buf();
    let index = std::mem::take(name_index);
    let (outcome, index) = tokio::task::spawn_blocking(move || {
        let mut index = index;
        let outcome = crate::sync::apply_batch_with_policy(&root_path, batch, &mut index, policy);
        (outcome, index)
    })
    .await?;
    *name_index = index;
    Ok(outcome)
}

async fn emit_sync_progress_updated_if_needed(
    state: &AppState,
    share_id: &str,
    processed_items: u64,
    total_items: Option<u64>,
) {
    let Some(total_items) = total_items.filter(|total| *total > 0) else {
        return;
    };

    if !state
        .read_sync
        .should_emit_progress_event(share_id, processed_items, Some(total_items))
        .await
    {
        return;
    }

    emit_one(
        &state.ticket_store,
        sync_event(
            share_id,
            SyncEvent::ProgressUpdated {
                share_id: share_id.to_string(),
                processed_items,
                total_items,
            },
        ),
    )
    .await;
}

/// Check if this node still has valid authorization for a joined share.
///
/// Returns `true` if:
/// - This node owns the share (always authorized), OR
/// - There is at least one non-expired, Cedar-permitted entitlement granting
///   access to this share.
///
/// This is a lightweight defence-in-depth check run before each sync cycle to
/// catch denials between enforcement sweeps.  Results are cached for
/// `AUTH_CACHE_TTL` to avoid re-evaluating Cedar policies on every cycle.
async fn is_share_still_authorized(
    state: &AppState,
    share_id: &str,
    cache: &mut Option<(tokio::time::Instant, bool)>,
) -> bool {
    const AUTH_CACHE_TTL: Duration = Duration::from_secs(30);

    if let Some((cached_at, result)) = cache
        && cached_at.elapsed() < AUTH_CACHE_TTL
    {
        return *result;
    }

    let result = evaluate_share_authorization(state, share_id).await;
    *cache = Some((tokio::time::Instant::now(), result));
    result
}

async fn evaluate_share_authorization(state: &AppState, share_id: &str) -> bool {
    // Owner's own shares always pass: if a watcher is running, this node owns the doc.
    if let Ok(doc_id) = crate::domain::space::SpaceId::from_str(share_id)
        && state.watchers.has_watcher(&doc_id).await
    {
        return true;
    }

    // Joiner side: if this node has actively joined this share, authorization is
    // delegated to the owner's enforcement loop (which denies sync at the protocol
    // level when entitlements expire). Local sync should continue.
    if let Ok(joined) = state.ticket_store.list_joined().await
        && joined.iter().any(|j| j.share_id == share_id)
    {
        return true;
    }

    // Owner side: check that at least one issued ticket for this share has a
    // non-expired, Cedar-allowed entitlement.
    let tickets = match state.ticket_store.list_projected_issued_tickets().await {
        Ok(t) => t,
        Err(_) => return true, // fail-open on query error
    };

    let now_ts = chrono::Utc::now().timestamp();
    for ticket in tickets.iter().filter(|t| t.share_id == share_id) {
        let entitlements = match state
            .ticket_store
            .projected_entitlements_for_ticket(&ticket.id)
            .await
        {
            Ok(e) => e,
            Err(_) => continue,
        };
        for ent in &entitlements {
            if ent.status != TicketStatus::Claimed {
                continue;
            }
            if let Some(ref cedar_policy) = ent.cedar_policy {
                let decision = state.policy_engine.evaluate_entitlement_validity(
                    &ent.entitlement_id,
                    share_id,
                    cedar_policy,
                    now_ts,
                );
                if decision.allowed {
                    return true;
                }
            } else {
                // No Cedar policy means unconditionally allowed.
                return true;
            }
        }
    }

    false
}

/// Start a background read-sync task that periodically mirrors remote doc
/// changes to the local filesystem.
pub async fn start_read_sync_background(
    state: Arc<AppState>,
    doc_id: crate::domain::space::SpaceId,
    root_path: PathBuf,
) {
    let share_id = doc_id.to_string();

    // ── Dual-write: emit ReadSyncStarted event ───────────────────────────
    emit_one(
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

    // ── Dual-write: emit WatcherStarted event ────────────────────
    emit_one(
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

// ── Share removal ────────────────────────────────────────────────────────────

/// Remove a Space: revoke all tickets/entitlements, stop the watcher, release
/// the node's own storage for the Space, and record activity.
///
/// The storage release is unconditional: the document is dropped, the
/// `mirror_state` rows and the joined ticket are deleted, and the Space's blob
/// hashes are staged for reclamation. `purge` adds the one step that touches
/// the user's files — deleting what a joined Space materialized. An owned
/// Space's source directory is never touched either way (SPACE-006).
pub async fn remove_share(
    state: &Arc<AppState>,
    share_id_str: &str,
    purge: bool,
) -> Result<(), AppError> {
    let share_id = crate::domain::space::SpaceId::from_str(share_id_str)
        .map_err(|_| AppError::bad_request("invalid share id"))?;

    // Verify the share exists. `Doc` has no `Drop` impl, so this open registers
    // a handle that only `close_all_doc_handles` releases — the storage release
    // below closes every handle but the one `drop_doc` itself takes.
    state
        .docs
        .open(crate::doc_keys::namespace_from_space_id(share_id))
        .await
        .map_err(|e| {
            tracing::error!(error = %e, "failed to open doc for removal");
            AppError::not_found("share not found")
        })?
        .ok_or_else(|| AppError::not_found("share not found"))?;

    // The document is the only complete list of what the Space references, so
    // its hashes are captured before the document is dropped. A Space whose
    // manifest cannot be read is still removable — the bytes then stay, and the
    // log names them rather than letting a blind sweep run.
    match crate::services::blob_reclaim::capture_space_hashes(state, share_id_str).await {
        Ok(hashes) => {
            crate::services::blob_reclaim::stage(state, share_id_str, &hashes)
                .await
                .map_err(|e| {
                    AppError::internal(format!("failed to stage blob reclamation: {e}"))
                })?;
        }
        Err(err) => tracing::error!(
            share_id = %share_id_str,
            error = %err,
            "removal cannot enumerate the Space's content; its bytes stay in the store"
        ),
    }

    let revoked_ticket_ids: Vec<String> = state
        .ticket_store
        .list_projected_issued_tickets()
        .await
        .map_err(|e| AppError::internal(format!("ticket projection failed: {e}")))?
        .into_iter()
        .filter(|ticket| {
            ticket.share_id == share_id_str
                && matches!(ticket.status, TicketStatus::Pending | TicketStatus::Claimed)
        })
        .map(|ticket| ticket.id)
        .collect();

    let share_grants = state
        .ticket_store
        .projected_peer_grants_for_share(share_id_str)
        .await
        .map_err(|e| AppError::internal(format!("peer grant projection failed: {e}")))?;
    let mut whitelist_revoked_peers = std::collections::BTreeSet::new();
    for grant in &share_grants {
        let remaining = state
            .ticket_store
            .projected_peer_grants_for_node(&grant.node_id)
            .await
            .map_err(|e| AppError::internal(format!("peer grant lookup failed: {e}")))?;
        let has_other_grants = remaining
            .iter()
            .any(|existing| existing.share_id != share_id_str);
        if !has_other_grants {
            whitelist_revoked_peers.insert(grant.node_id.clone());
        }
    }

    let mut events = vec![
        sync_event(
            share_id_str,
            SyncEvent::WatcherStopped {
                share_id: share_id_str.to_owned(),
            },
        ),
        sync_event(
            share_id_str,
            SyncEvent::AllStopped {
                share_id: share_id_str.to_owned(),
            },
        ),
    ];
    for ticket_id in &revoked_ticket_ids {
        events.push(ticket_event(
            ticket_id,
            crate::domain::ticket_reducer::TicketEvent::Revoked,
        ));
    }
    for grant in &share_grants {
        events.push(peer_event(
            &grant.node_id,
            crate::domain::peer_reducer::PeerEvent::GrantRevoked {
                node_id: grant.node_id.clone(),
                share_id: grant.share_id.clone(),
            },
        ));
    }
    for peer_id in &whitelist_revoked_peers {
        events.push(peer_event(
            peer_id,
            crate::domain::peer_reducer::PeerEvent::WhitelistRevoked {
                node_id: peer_id.clone(),
            },
        ));
    }
    emit_strict(&state.ticket_store, &events)
        .await
        .map_err(|e| AppError::internal(format!("failed to remove share state: {e}")))?;

    // Stop the watcher for this share
    state.watchers.stop_watcher(&share_id).await;
    let _ = state.read_sync.stop_doc(&share_id).await;
    for peer_id in whitelist_revoked_peers {
        if let Ok(id) = iroh::EndpointId::from_str(&peer_id) {
            state.auth.revoke(id);
        }
    }

    // Clean up blob share index for this share
    state.blob_share_index.deregister_share(share_id_str).await;

    // Remove content providers for this share
    state.content_providers.remove_space(share_id_str).await;

    if purge {
        remove_materialized_mirror(state, share_id_str).await?;
    }
    release_share_storage(state, share_id, share_id_str).await?;

    // Record activity event
    state
        .record_activity(
            ActivityEventKind::ShareRemoved,
            format!(
                "{} share {share_id_str}",
                if purge { "Purged" } else { "Removed" }
            ),
            Some(share_id_str.to_owned()),
            None,
            None,
        )
        .await;

    Ok(())
}

/// Deletes the files a joined Space materialized. Only `purge` reaches this:
/// an owned Space's source directory is never touched (SPACE-006), and a
/// removal without `purge` leaves the user's files alone (SPACE-005).
///
/// Runs before [`release_share_storage`], which deletes the rows naming the
/// files and the mirror root.
async fn remove_materialized_mirror(state: &AppState, share_id_str: &str) -> Result<(), AppError> {
    let internal = |what: &str, e: &dyn std::fmt::Display| {
        AppError::internal(format!("failed to purge share: {what}: {e}"))
    };

    let joined = state
        .ticket_store
        .list_joined()
        .await
        .map_err(|e| internal("list joined tickets", &e))?
        .into_iter()
        .filter(|row| row.share_id == share_id_str)
        .collect::<Vec<_>>();

    if joined.is_empty() {
        return Ok(());
    }

    let root = match state.mirror_state.get_read_mirror_root(share_id_str).await {
        Ok(Some(root)) => Some(root),
        _ => joined.iter().find_map(|row| row.root_path.clone()),
    };
    let Some(root) = root else {
        return Ok(());
    };
    let mirrored = state
        .mirror_state
        .list_mirrored_entries_sorted(share_id_str)
        .await
        .map_err(|e| internal("list mirrored entries", &e))?;
    let relative_paths: Vec<String> = mirrored.into_iter().map(|e| e.relative_path).collect();
    remove_materialized_files(PathBuf::from(root), relative_paths)
        .await
        .map_err(|e| internal("remove materialized directory", &e))?;
    Ok(())
}

/// Releases the node's own storage for a removed Space: its SQL rows, its
/// joined ticket and the document itself. The blob bytes go through the staged
/// reclamation [`remove_share`] set up, not here.
///
/// The removal marker written by [`remove_share`] keeps the namespace dead
/// across restarts even if a step here fails; a retry is idempotent.
async fn release_share_storage(
    state: &AppState,
    share_id: crate::domain::space::SpaceId,
    share_id_str: &str,
) -> Result<(), AppError> {
    let internal = |what: &str, e: &dyn std::fmt::Display| {
        AppError::internal(format!("failed to release share storage: {what}: {e}"))
    };

    state
        .mirror_state
        .purge_share(share_id_str)
        .await
        .map_err(|e| internal("delete mirror state", &e))?;
    state
        .ticket_store
        .delete_joined_for_share(share_id_str)
        .await
        .map_err(|e| internal("delete joined ticket", &e))?;

    let namespace_id = crate::doc_keys::namespace_from_space_id(share_id);
    close_all_doc_handles(&state.docs, namespace_id)
        .await
        .map_err(|e| internal("close document handles", &e))?;
    state
        .docs
        .drop_doc(namespace_id)
        .await
        .map_err(|e| internal("drop document", &e))?;
    Ok(())
}

/// `drop_doc` refuses a replica held open by more than one handle, and the
/// docs engine counts one handle per `open` call that was never closed. Closes
/// all but the handle `drop_doc` itself releases.
async fn close_all_doc_handles(
    docs: &DocsApi,
    share_id: iroh_docs::NamespaceId,
) -> anyhow::Result<()> {
    let Some(doc) = docs.open(share_id).await? else {
        return Ok(());
    };
    let handles = doc.status().await?.handles;
    for _ in 1..handles {
        doc.close().await?;
    }
    Ok(())
}

/// Deletes the mirrored files under `root`, prunes the directories that
/// emptied, and removes `root` itself when nothing else lives in it. Files
/// the user keeps next to the mirror (see the local-mirror conflict rule) are
/// left alone, so `root` survives in that case.
async fn remove_materialized_files(
    root: PathBuf,
    relative_paths: Vec<String>,
) -> std::io::Result<()> {
    use std::path::Component;

    tokio::task::spawn_blocking(move || {
        if !root.is_absolute() {
            return Err(std::io::Error::other("materialized root is not absolute"));
        }
        let mut dirs = BTreeSet::new();
        for rel in relative_paths {
            let rel = std::path::Path::new(&rel);
            if rel.components().any(|c| !matches!(c, Component::Normal(_))) {
                continue;
            }
            match std::fs::remove_file(root.join(rel)) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(e),
            }
            let mut parent = rel.parent();
            while let Some(dir) = parent.filter(|p| !p.as_os_str().is_empty()) {
                dirs.insert(root.join(dir));
                parent = dir.parent();
            }
        }
        for dir in dirs.iter().rev() {
            let _ = std::fs::remove_dir(dir);
        }
        match std::fs::remove_dir(&root) {
            Ok(()) => Ok(()),
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::NotFound | std::io::ErrorKind::DirectoryNotEmpty
                ) =>
            {
                Ok(())
            }
            Err(e) => Err(e),
        }
    })
    .await
    .map_err(std::io::Error::other)?
}

// ── Per-space author resolution ──────────────────────────────────────────────

/// Resolve the AuthorId for a given space from the `space_authors` table.
///
/// Every space must have a per-space author. Missing entries are an error.
pub async fn resolve_space_author(
    state: &AppState,
    share_id: &str,
) -> anyhow::Result<iroh_docs::AuthorId> {
    resolve_space_author_from(&state.mirror_state, share_id).await
}

/// Resolve the per-space author from the mirror state alone.
///
/// Presence of this author is the local write identity for the Space: an owner
/// and a write joiner have one, a read-only joiner does not.
pub async fn resolve_space_author_from(
    mirror_state: &crate::store::mirror_state::MirrorStateStore,
    share_id: &str,
) -> anyhow::Result<iroh_docs::AuthorId> {
    let author_str = mirror_state
        .get_space_author(share_id)
        .await?
        .ok_or_else(|| anyhow::anyhow!("no per-space author found for space {share_id}"))?;
    author_str
        .parse::<iroh_docs::AuthorId>()
        .map_err(|e| anyhow::anyhow!("invalid stored AuthorId: {e}"))
}

// ── Space listing ────────────────────────────────────────────────────────────

/// List all locally-known spaces as domain objects.
pub async fn list_spaces(state: &AppState) -> Vec<crate::domain::space::Space> {
    use crate::domain::space::Space;

    let mut spaces = Vec::new();

    let removed_share_ids = match state.ticket_store.removed_share_ids().await {
        Ok(ids) => ids,
        Err(err) => {
            tracing::error!(error = %err, "failed to load the removal projection for space listing");
            BTreeSet::new()
        }
    };

    if let Ok(mut stream) = state.docs.list().await {
        while let Some(Ok((doc_id, capability))) = stream.next().await {
            let space_id = crate::doc_keys::space_id_from_namespace(doc_id);
            let share_id_str = space_id.to_string();
            if removed_share_ids.contains(&share_id_str) {
                continue;
            }
            let name = read_doc_string_key(state, &space_id, crate::doc_keys::META_NAME).await;
            let created_at =
                read_doc_string_key(state, &space_id, crate::doc_keys::META_CREATED_AT).await;

            let root_path = match state.mirror_state.get_read_mirror_root(&share_id_str).await {
                Ok(Some(local_root)) => Some(local_root),
                _ => read_doc_string_key(state, &space_id, crate::doc_keys::META_ROOT_PATH).await,
            };

            spaces.push(Space {
                id: space_id,
                name,
                created_at,
                root_path: root_path.map(std::path::PathBuf::from),
                capability: crate::doc_keys::space_capability_from_kind(capability),
            });
        }
    }

    spaces
}

// ── Share creation ───────────────────────────────────────────────────────────

/// Result of creating a new share (space).
pub struct CreatedShare {
    pub id: crate::domain::space::SpaceId,
    pub name: String,
    pub created_at: String,
    pub root_path: Option<String>,
}

/// Create a new share (space): iroh doc + metadata + optional bidirectional sync.
pub async fn create_share(
    state: Arc<AppState>,
    name: String,
    root_path: Option<String>,
) -> Result<CreatedShare, AppError> {
    use crate::fs::{RootPathPurpose, validate_root_path};

    if let Some(ref path) = root_path {
        validate_root_path(PathBuf::from(path).as_path(), RootPathPurpose::ShareSource)
            .map_err(|err| AppError::bad_request(format!("invalid rootPath: {err}")))?;
    }

    let doc = state
        .docs
        .create()
        .await
        .map_err(|e| AppError::internal(format!("failed to create doc: {e}")))?;

    // Per-space author: generate a fresh AuthorId instead of using the node's
    // default, so that peers with access to multiple spaces cannot correlate
    // the same AuthorId across spaces.
    let author_id = state
        .docs
        .author_create()
        .await
        .map_err(|e| AppError::internal(format!("failed to create per-space author: {e}")))?;
    let share_id_str = doc.id().to_string();
    state
        .mirror_state
        .upsert_space_author(&share_id_str, &author_id.to_string())
        .await
        .map_err(|e| AppError::internal(format!("failed to persist space author: {e}")))?;

    let created_at = chrono::Utc::now().to_rfc3339();

    let name_hash = doc
        .set_bytes(
            author_id,
            crate::doc_keys::META_NAME,
            name.as_bytes().to_vec(),
        )
        .await
        .map_err(|e| AppError::internal(format!("failed to set name: {e}")))?;
    let created_at_hash = doc
        .set_bytes(
            author_id,
            crate::doc_keys::META_CREATED_AT,
            created_at.as_bytes().to_vec(),
        )
        .await
        .map_err(|e| AppError::internal(format!("failed to set createdAt: {e}")))?;

    // Metadata blobs are share-scoped under the deny-by-default blob auth
    // policy: peers need a grant for this share to fetch them.
    state
        .blob_share_index
        .register_batch(&[name_hash, created_at_hash], &share_id_str)
        .await;

    let space_id = crate::doc_keys::space_id_from_namespace(doc.id());

    if let Some(ref path) = root_path {
        start_bidirectional_sync(state.clone(), space_id, PathBuf::from(path), "shareCreate").await;
    }

    state
        .record_activity(
            ActivityEventKind::ShareCreated,
            format!("Created share {space_id}"),
            Some(space_id.to_string()),
            None,
            None,
        )
        .await;

    Ok(CreatedShare {
        id: space_id,
        name,
        created_at,
        root_path,
    })
}

// ── Ticket issuance ──────────────────────────────────────────────────────────

/// Result of issuing a ticket for a share.
pub struct IssuedTicket {
    pub ticket_id: String,
    pub ticket_string: String,
    pub created_at: String,
    pub expires_at: Option<String>,
    /// Deadline for redeeming the invite issued with this call.
    pub link_expires_at: Option<String>,
    pub constraints: Vec<crate::ticket_policy::TicketConstraint>,
    pub constraints_label: String,
    pub entitlements: Vec<crate::entitlement_store::StoredEntitlement>,
}

/// Create a batch of entitlement records for a ticket.
fn create_entitlement_batch(
    ticket_id: &str,
    share_id: &str,
    count: u32,
    constraints: &[crate::ticket_policy::TicketConstraint],
    expires_at: &Option<String>,
    link_expires_at: Option<&str>,
    created_at: &str,
) -> Vec<crate::entitlement_store::StoredEntitlement> {
    use crate::ticket_policy::{TicketConstraint, TicketPolicyEngine};

    let created_ts = chrono::DateTime::parse_from_rfc3339(created_at)
        .map(|dt| dt.timestamp())
        .unwrap_or(0);

    let count = count.max(1) as usize;
    let max_uses = constraints
        .iter()
        .find_map(|c| match c {
            TicketConstraint::MaxUses { max } => Some(*max),
            #[allow(unreachable_patterns)]
            _ => None,
        })
        .unwrap_or(1);
    let constraints_vec: Vec<_> = constraints.to_vec();

    (0..count)
        .map(|_| {
            let ent_id = uuid::Uuid::new_v4().to_string();
            let cedar = TicketPolicyEngine::generate_entitlement_permit_policy(
                &ent_id,
                share_id,
                &constraints_vec,
                created_ts,
            );
            crate::entitlement_store::StoredEntitlement {
                entitlement_id: ent_id,
                issued_ticket_id: ticket_id.to_string(),
                grantee_node_id: None,
                status: TicketStatus::Pending,
                max_uses,
                use_count: 0,
                expires_at: expires_at.clone(),
                link_expires_at: link_expires_at.map(str::to_string),
                created_at: created_at.to_string(),
                cedar_policy: Some(cedar),
                expiry_cascade_done: false,
            }
        })
        .collect()
}

/// Issue a share ticket: generate iroh ticket, Cedar policy, and entitlement records.
pub async fn issue_ticket(
    state: &AppState,
    share_id: &str,
    mode: &str,
    expires_at: Option<String>,
    constraints: Option<Vec<crate::ticket_policy::TicketConstraint>>,
    entitlement_count: u32,
    link_ttl_secs: Option<i64>,
) -> Result<IssuedTicket, AppError> {
    use crate::ticket_policy::{
        TicketPolicyEngine, constraints_display_label, default_constraints,
    };

    let created_at = chrono::Utc::now().to_rfc3339();
    let created_ts = chrono::DateTime::parse_from_rfc3339(&created_at)
        .map(|dt| dt.timestamp())
        .unwrap_or(0);
    let constraints = constraints.unwrap_or_else(default_constraints);
    // The link deadline is decided before anything is written: a missing TTL
    // or a link that would outlive its access rejects the whole request.
    let (link_expires_at, link_deadline) =
        crate::services::invite_service::link_deadline(created_ts, link_ttl_secs)?;
    crate::services::invite_service::ensure_link_within_access(
        link_deadline,
        crate::services::invite_service::access_deadline(
            expires_at.as_deref(),
            &constraints,
            created_ts,
        ),
    )?;

    let space_id = crate::domain::space::SpaceId::from_str(share_id)
        .map_err(|_| AppError::bad_request("invalid share id"))?;

    let doc = state
        .docs
        .open(crate::doc_keys::namespace_from_space_id(space_id))
        .await
        .map_err(|e| {
            tracing::error!(error = %e, "failed to open doc for ticket generation");
            AppError::bad_request("share not found")
        })?
        .ok_or_else(|| AppError::bad_request("share not found"))?;

    let share_mode = match mode {
        "Write" => iroh_docs::api::protocol::ShareMode::Write,
        _ => iroh_docs::api::protocol::ShareMode::Read,
    };

    let ticket = doc
        .share(
            share_mode,
            iroh_docs::api::protocol::AddrInfoOptions::RelayAndAddresses,
        )
        .await
        .map_err(|e| {
            tracing::error!(error = %e, "failed to generate ticket");
            AppError::internal("failed to generate ticket")
        })?;

    let ticket_id = crate::ticket_store::next_ticket_id(state);
    let ticket_str = ticket.to_string();
    let cedar_policy =
        TicketPolicyEngine::generate_permit_policy(&ticket_id, share_id, &constraints, created_ts);
    let constraints_label = constraints_display_label(&constraints);

    let existing_ticket = state
        .ticket_store
        .list_projected_issued_tickets()
        .await
        .ok()
        .and_then(|tickets| {
            tickets.into_iter().find(|existing| {
                existing.ticket == ticket_str
                    || (existing.share_id == share_id && existing.mode == mode)
            })
        });
    if let Some(existing) = existing_ticket {
        if matches!(existing.status, TicketStatus::Revoked) {
            return Err(AppError::conflict(
                "cannot issue new link: the underlying ticket is revoked — \
                 create a new share to generate a fresh ticket"
                    .to_string(),
            ));
        }

        if matches!(existing.status, TicketStatus::Pending) {
            let ticket_created_ts = chrono::DateTime::parse_from_rfc3339(&existing.created_at)
                .map(|dt| dt.timestamp())
                .unwrap_or(0);
            let access = crate::services::invite_service::access_deadline(
                existing.expires_at.as_deref(),
                &existing.constraints,
                ticket_created_ts,
            );
            // An elapsed window is re-issued, not extended: extend anchors new
            // links at the dead window and would reject every request.
            if !access.is_some_and(|deadline| deadline <= chrono::Utc::now()) {
                return extend_pending_ticket(
                    state,
                    &existing,
                    entitlement_count,
                    &constraints,
                    &created_at,
                    access,
                    link_expires_at.as_str(),
                )
                .await;
            }
        }

        let count = entitlement_count.max(1);
        let new_entitlements = create_entitlement_batch(
            &existing.id,
            share_id,
            count,
            &constraints,
            &expires_at,
            Some(link_expires_at.as_str()),
            &created_at,
        );

        let mut events = vec![ticket_event(
            &existing.id,
            crate::domain::ticket_reducer::TicketEvent::ReIssued {
                additional_entitlements: count as u64,
                window: Some(crate::domain::ticket_reducer::TicketWindow {
                    created_at: created_at.clone(),
                    expires_at: expires_at.clone(),
                    constraints: constraints.clone(),
                }),
            },
        )];
        for ent in &new_entitlements {
            events.push(ticket_event(
                &existing.id,
                crate::domain::ticket_reducer::TicketEvent::EntitlementCreated {
                    entitlement_id: ent.entitlement_id.clone(),
                    max_uses: ent.max_uses,
                    link_expires_at: ent.link_expires_at.clone(),
                },
            ));
        }
        emit_strict(&state.ticket_store, &events)
            .await
            .map_err(|e| AppError::internal(format!("failed to store re-issue events: {e}")))?;

        // Wake the enforcement task if this ticket has a deadline.
        if expires_at.is_some() {
            state.expiry_notify.notify_one();
        }

        state
            .record_activity(
                ActivityEventKind::TicketIssued,
                format!("Re-issued {mode} ticket for share {share_id} ({count} new entitlements)"),
                Some(share_id.to_owned()),
                None,
                Some(existing.id.clone()),
            )
            .await;

        return Ok(IssuedTicket {
            ticket_id: existing.id,
            ticket_string: existing.ticket,
            created_at,
            expires_at,
            link_expires_at: Some(link_expires_at),
            constraints,
            constraints_label,
            entitlements: new_entitlements,
        });
    }

    let stored = StoredIssuedTicket {
        id: ticket_id.clone(),
        share_id: share_id.to_owned(),
        mode: mode.to_owned(),
        ticket: ticket_str.clone(),
        status: TicketStatus::Pending,
        created_at: created_at.clone(),
        expires_at: expires_at.clone(),
        link_expires_at: Some(link_expires_at.clone()),
        use_count: 0,
        constraints: constraints.clone(),
        cedar_policy: Some(cedar_policy),
    };

    let count = entitlement_count.max(1);
    let entitlements = create_entitlement_batch(
        &stored.id,
        share_id,
        count,
        &constraints,
        &expires_at,
        Some(link_expires_at.as_str()),
        &stored.created_at,
    );

    let max_uses_per = constraints
        .iter()
        .find_map(|constraint| match constraint {
            crate::ticket_policy::TicketConstraint::MaxUses { max } => Some(*max),
            #[allow(unreachable_patterns)]
            _ => None,
        })
        .unwrap_or(1);

    let mut events = vec![ticket_event(
        &stored.id,
        crate::domain::ticket_reducer::TicketEvent::Issued {
            ticket_id: stored.id.clone(),
            share_id: share_id.to_owned(),
            mode: mode.to_owned(),
            ticket: ticket_str.clone(),
            created_at: stored.created_at.clone(),
            expires_at: expires_at.clone(),
            link_expires_at: stored.link_expires_at.clone(),
            constraints: constraints.clone(),
            cedar_policy: stored.cedar_policy.clone(),
            entitlement_count: count as u64,
            max_uses_per_entitlement: max_uses_per,
        },
    )];
    for ent in &entitlements {
        events.push(ticket_event(
            &stored.id,
            crate::domain::ticket_reducer::TicketEvent::EntitlementCreated {
                entitlement_id: ent.entitlement_id.clone(),
                max_uses: ent.max_uses,
                link_expires_at: ent.link_expires_at.clone(),
            },
        ));
    }
    emit_strict(&state.ticket_store, &events)
        .await
        .map_err(|e| AppError::internal(format!("failed to store issued ticket events: {e}")))?;

    // Wake the enforcement task if this ticket has a deadline.
    if expires_at.is_some() {
        state.expiry_notify.notify_one();
    }

    state
        .record_activity(
            ActivityEventKind::TicketIssued,
            format!("Issued {mode} ticket for share {share_id}"),
            Some(share_id.to_owned()),
            None,
            Some(stored.id.clone()),
        )
        .await;

    Ok(IssuedTicket {
        ticket_id: stored.id,
        ticket_string: ticket_str,
        created_at: stored.created_at,
        expires_at,
        link_expires_at: stored.link_expires_at,
        constraints,
        constraints_label,
        entitlements,
    })
}

/// Allocate a fresh entitlement on an existing `Pending` ticket.
///
/// The ticket string is deterministic per doc+mode+node, so a Space keeps one
/// `Pending` ticket across calls while every call owns its own link: an
/// entitlement is bound to its claimant for good, never recycled. The ticket's
/// claim ceiling follows its entitlements — the claim gate judges it against the
/// number of consumer bindings — so it is raised to cover every claimable link.
async fn extend_pending_ticket(
    state: &AppState,
    existing: &StoredIssuedTicket,
    entitlement_count: u32,
    constraints: &[crate::ticket_policy::TicketConstraint],
    created_at: &str,
    access: Option<chrono::DateTime<chrono::Utc>>,
    link_expires_at: &str,
) -> Result<IssuedTicket, AppError> {
    use crate::domain::ticket_reducer::TicketEvent;

    // The new entitlement inherits the ticket's access deadline, so that is the
    // access the link has to fit inside — not the window the request asked for.
    let link_deadline = chrono::DateTime::parse_from_rfc3339(link_expires_at)
        .map(|deadline| deadline.with_timezone(&chrono::Utc))
        .map_err(|_| AppError::internal("invalid link deadline"))?;
    crate::services::invite_service::ensure_link_within_access(link_deadline, access)?;

    let outstanding = state
        .ticket_store
        .projected_entitlements_for_ticket(&existing.id)
        .await
        .map_err(|e| AppError::internal(format!("failed to load ticket entitlements: {e}")))?
        .into_iter()
        .filter(|entitlement| matches!(entitlement.status, TicketStatus::Pending))
        .count();
    let bound_consumers = state
        .ticket_store
        .projected_consumer_bindings(&existing.id)
        .await
        .map_err(|e| AppError::internal(format!("failed to load ticket consumer bindings: {e}")))?
        .len();

    let count = entitlement_count.max(1);
    // A link never outlives its ticket: the ticket's window is the only expiry
    // the projection can rebuild for a new entitlement.
    let entitlements = create_entitlement_batch(
        &existing.id,
        &existing.share_id,
        count,
        constraints,
        &existing.expires_at,
        Some(link_expires_at),
        created_at,
    );

    let mut effective_constraints = existing.constraints.clone();
    let mut events = Vec::new();
    let claimable = (bound_consumers as u64)
        .saturating_add(outstanding as u64)
        .saturating_add(count as u64);
    if crate::ticket_policy::max_uses_of(&effective_constraints).is_none_or(|max| claimable > max) {
        crate::ticket_policy::set_max_uses(&mut effective_constraints, claimable);
        events.push(ticket_event(
            &existing.id,
            TicketEvent::ConstraintsUpdated {
                new_max_uses: Some(claimable),
                constraints: None,
            },
        ));
    }
    for entitlement in &entitlements {
        events.push(ticket_event(
            &existing.id,
            TicketEvent::EntitlementCreated {
                entitlement_id: entitlement.entitlement_id.clone(),
                max_uses: entitlement.max_uses,
                link_expires_at: entitlement.link_expires_at.clone(),
            },
        ));
    }
    emit_strict(&state.ticket_store, &events)
        .await
        .map_err(|e| AppError::internal(format!("failed to store issued ticket events: {e}")))?;

    state
        .record_activity(
            ActivityEventKind::TicketIssued,
            format!(
                "Issued {} ticket for share {} ({count} new entitlements)",
                existing.mode, existing.share_id
            ),
            Some(existing.share_id.clone()),
            None,
            Some(existing.id.clone()),
        )
        .await;

    Ok(IssuedTicket {
        ticket_id: existing.id.clone(),
        ticket_string: existing.ticket.clone(),
        created_at: created_at.to_string(),
        expires_at: existing.expires_at.clone(),
        link_expires_at: Some(link_expires_at.to_string()),
        constraints_label: crate::ticket_policy::constraints_display_label(&effective_constraints),
        constraints: effective_constraints,
        entitlements,
    })
}

// ── Conflict resolution ──────────────────────────────────────────────────────

/// Resolve a single sync conflict using the specified strategy.
///
/// Strategies:
/// - `keep_local`: The local file stays as-is; the conflict is simply dismissed.
/// - `keep_remote`: Re-download the remote blob and overwrite the local file.
/// - `keep_both`: Rename the local file to `<name>.conflict.<ext>` and then
///   download the remote version to the original path.
pub async fn resolve_conflict(
    state: &AppState,
    share_id: &str,
    relative_path: &str,
    kind: ConflictKind,
    strategy: ConflictResolveStrategy,
) -> Result<Json<ConflictResolveResponse>, AppError> {
    // Verify the conflict exists (active)
    let conflicts = state
        .mirror_state
        .list_active_conflicts(share_id)
        .await
        .map_err(|e| AppError::internal(format!("failed to query conflicts: {e}")))?;

    let conflict = conflicts
        .iter()
        .find(|c| c.relative_path == relative_path && c.kind == kind)
        .ok_or_else(|| {
            AppError::bad_request(format!(
                "no active conflict for path '{relative_path}' with kind '{}'",
                kind.as_str()
            ))
        })?;

    match strategy {
        ConflictResolveStrategy::KeepLocal => {
            // Just dismiss the conflict — local file stays as-is.
        }
        ConflictResolveStrategy::KeepRemote | ConflictResolveStrategy::KeepBoth => {
            // Get the mirror root (only needed when touching files)
            let mirror_root = state
                .mirror_state
                .get_read_mirror_root(share_id)
                .await
                .map_err(|e| AppError::internal(format!("failed to get mirror root: {e}")))?
                .ok_or_else(|| {
                    AppError::internal(format!("no mirror root configured for share {share_id}"))
                })?;

            if !crate::fs::is_writable_root(Path::new(&mirror_root)) {
                return Err(AppError::conflict(format!(
                    "share root {mirror_root} is not writable by this process; the remote version cannot be applied there"
                )));
            }

            tokio::fs::create_dir_all(&mirror_root)
                .await
                .map_err(|e| AppError::internal(format!("failed to create mirror root: {e}")))?;
            let root = crate::sync::SafeRoot::new(Path::new(&mirror_root))
                .map_err(|e| AppError::internal(format!("failed to resolve mirror root: {e}")))?;
            let rel = crate::sync::SafeRelativePath::parse(conflict.relative_path.as_bytes())
                .map_err(|e| AppError::bad_request(format!("unsafe conflict path: {e}")))?;
            let rows = state
                .mirror_state
                .list_name_map(share_id)
                .await
                .map_err(|e| AppError::internal(format!("failed to load name map: {e}")))?;
            let mut name_index = crate::sync::NameMapIndex::from_rows(rows);
            let policy = state
                .mirror_state
                .local_name_policy_for_root(share_id, root.canonical());
            let resolved =
                crate::sync::resolve_wire_path(&policy, &mut name_index, &rel, |parent| {
                    root.list_dir(parent)
                })
                .map_err(|e| AppError::internal(format!("failed to resolve local path: {e}")))?;
            let local = resolved.local;

            if strategy == ConflictResolveStrategy::KeepBoth
                && std::fs::symlink_metadata(root.canonical().join(local.to_path())).is_ok()
            {
                let conflict_local = make_conflict_path(&local)?;
                root.rename(&local, &conflict_local)
                    .map_err(|e| AppError::internal(format!("failed to rename local file: {e}")))?;
            }
            apply_remote_content(state, share_id, relative_path, &root, &local).await?;
            for entry in &resolved.entries {
                state
                    .mirror_state
                    .upsert_name_map(share_id, entry)
                    .await
                    .map_err(|e| {
                        AppError::internal(format!("failed to record name map row: {e}"))
                    })?;
            }
        }
    }

    // Clear the conflict from the store
    state
        .mirror_state
        .clear_conflict(share_id, relative_path, kind)
        .await
        .map_err(|e| AppError::internal(format!("failed to clear conflict: {e}")))?;

    // Record activity event for audit trail
    state
        .record_activity(
            ActivityEventKind::ConflictResolved,
            format!(
                "Conflict on '{}' resolved via {:?}",
                relative_path, strategy
            ),
            Some(share_id.to_string()),
            None,
            None,
        )
        .await;

    Ok(Json(ConflictResolveResponse {
        resolved: true,
        message: format!("conflict resolved via {strategy:?}"),
    }))
}

/// Fetch the latest remote content for a file from the iroh doc and write it
/// to disk through the mirror root's directory handles.
async fn apply_remote_content(
    state: &AppState,
    share_id: &str,
    relative_path: &str,
    root: &crate::sync::SafeRoot,
    local: &crate::sync::LocalRelPath,
) -> Result<(), AppError> {
    let space_id = crate::domain::space::SpaceId::from_str(share_id)
        .map_err(|e| AppError::internal(format!("invalid share_id: {e}")))?;

    let doc = state
        .docs
        .open(crate::doc_keys::namespace_from_space_id(space_id))
        .await
        .map_err(|e| AppError::internal(format!("failed to open doc: {e}")))?
        .ok_or_else(|| AppError::internal("document not found".to_string()))?;

    let key = crate::doc_keys::file_key(relative_path);
    let entry = doc
        .get_one(Query::single_latest_per_key().key_exact(&key))
        .await
        .map_err(|e| AppError::internal(format!("failed to query doc entry: {e}")))?
        .ok_or_else(|| {
            AppError::bad_request(format!(
                "no remote entry found for '{relative_path}' — cannot apply remote content"
            ))
        })?;

    let (mut blob, _) = crate::sync::multi_source_download::fetch_blob_multi_source(
        state,
        share_id,
        &entry.content_hash().to_string(),
    )
    .await
    .map_err(|e| AppError::internal(format!("failed to fetch blob: {e:#}")))?;

    // Ensure parent dir exists
    if let Some(parent) = local.parent() {
        root.ensure_dir_all(&parent)
            .map_err(|e| AppError::internal(format!("failed to create parent dirs: {e}")))?;
    }

    // The write streams the blob out of the store, and reading a chunk blocks
    // the calling thread, so it runs on the blocking pool rather than on a
    // runtime worker. The root is re-anchored there: its directory handle is
    // not shared across threads.
    let canonical_root = root.canonical().to_path_buf();
    let local = local.clone();
    tokio::task::spawn_blocking(move || {
        let root = crate::sync::SafeRoot::new(&canonical_root)
            .map_err(crate::sync::ContainmentError::Io)?;
        root.write_atomic_from_chunks(&local, &mut blob, crate::sync::WriteMode::Replace)
    })
    .await
    .map_err(|e| AppError::internal(format!("failed to join the file write: {e}")))?
    .map_err(|e| AppError::internal(format!("failed to write file: {e}")))?;

    Ok(())
}

/// Generate a conflict name: `foo.txt` → `foo.conflict.txt`, `bar` → `bar.conflict`
fn make_conflict_path(
    path: &crate::sync::LocalRelPath,
) -> Result<crate::sync::LocalRelPath, AppError> {
    let name = String::from_utf8_lossy(path.file_name()).into_owned();
    let (stem, ext) = match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => (stem.to_string(), Some(ext.to_string())),
        _ => (name.clone(), None),
    };
    let conflict_name = match ext {
        Some(e) => format!("{stem}.conflict.{e}"),
        None => format!("{stem}.conflict"),
    };
    path.parent()
        .unwrap_or_default()
        .join_segment(conflict_name.as_bytes())
        .map_err(|e| AppError::internal(format!("invalid conflict name: {e}")))
}

/// Resolve all active conflicts for a share using a single strategy.
pub async fn resolve_all_conflicts(
    state: &AppState,
    share_id: &str,
    strategy: ConflictResolveStrategy,
) -> Result<Json<BulkConflictResolveResponse>, AppError> {
    let conflicts = state
        .mirror_state
        .list_active_conflicts(share_id)
        .await
        .map_err(|e| AppError::internal(format!("failed to query conflicts: {e}")))?;

    if conflicts.is_empty() {
        return Ok(Json(BulkConflictResolveResponse {
            resolved_count: 0,
            failed_count: 0,
            message: "no active conflicts".to_string(),
        }));
    }

    let total = conflicts.len();
    let mut resolved_count = 0;
    let mut failed_count = 0;

    for conflict in &conflicts {
        match resolve_conflict(
            state,
            share_id,
            &conflict.relative_path,
            conflict.kind,
            strategy,
        )
        .await
        {
            Ok(_) => resolved_count += 1,
            Err(e) => {
                tracing::warn!(
                    share_id,
                    path = %conflict.relative_path,
                    error = %e,
                    "failed to resolve conflict in bulk operation"
                );
                failed_count += 1;
            }
        }
    }

    Ok(Json(BulkConflictResolveResponse {
        resolved_count,
        failed_count,
        message: format!("resolved {resolved_count}/{total} conflicts via {strategy:?}"),
    }))
}
