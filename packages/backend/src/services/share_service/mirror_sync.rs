//! The read-mirror sync cycle: manifest ingestion, planning, batch apply and progress.

use std::path::PathBuf;
use std::time::Duration;

use super::queries::fetch_meta_sizes;
use futures_util::StreamExt;
use iroh_docs::store::Query;

use crate::AppState;
use crate::activity::ActivityEventKind;
use crate::api_types::SyncPhase;
use crate::domain::sync_reducer::SyncEvent;
use crate::error::AppError;
use crate::mirror_state::ConflictKind;
use crate::mirror_state::MirrorStateBatchOp;
use crate::reconciler::IncomingManifestEntry;
use crate::reconciler::ReconcilerConfig;
use crate::store::event_emitter::emit_one_best_effort;
use crate::store::event_emitter::sync_event;
use crate::sync::FsApplyContent;
use crate::sync::FsApplyResultKind;
use crate::sync::FsApplyWork;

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
    let mut local_candidates = Vec::new();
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
        local_candidates.push(rel_path);
    }
    state
        .mirror_state
        .insert_missing_local_extras(&share_id, local_candidates)
        .await?;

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
            let rel_path = String::from_utf8(rel_path.as_bytes().to_vec())
                .expect("the wire grammar accepts only valid UTF-8");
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

    record_compat_entries(state, &share_id, &apply_outcome.compat_entries).await?;

    // Persist all apply outcomes and newly detected reconciliation conflicts in
    // a single SQLite transaction.
    let processed = apply_outcome.results.len() as u64;
    let db_ops = collect_sync_batch_ops(apply_outcome.results, plan.new_conflicts);
    state.mirror_state.apply_batch(&share_id, db_ops).await?;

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
pub(crate) async fn flush_apply_batch(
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

/// Persist the name-map rows of an apply batch and report each as activity.
pub(crate) async fn record_compat_entries(
    state: &AppState,
    share_id: &str,
    entries: &[crate::sync::CompatEntry],
) -> anyhow::Result<()> {
    for entry in entries {
        state
            .mirror_state
            .upsert_name_map(share_id, entry)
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
            .record_activity(kind, message, Some(share_id.to_string()), None, None)
            .await;
    }
    Ok(())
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

    emit_one_best_effort(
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

/// The mirror rows and conflicts one batch of apply results leaves behind.
pub(crate) fn collect_sync_batch_ops(
    results: Vec<crate::sync::apply::FsApplyResult>,
    new_conflicts: Vec<crate::mirror_state::SyncConflict>,
) -> Vec<MirrorStateBatchOp> {
    let mut ops = Vec::with_capacity(results.len() + new_conflicts.len());
    for result in results {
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
                    ops.push(MirrorStateBatchOp::DeleteEntry {
                        relative_path: old_path,
                    });
                }
                if let Some(content_hash) = content_hash
                    && let Some(last_seen_revision) = last_seen_revision
                {
                    ops.push(MirrorStateBatchOp::UpsertEntry {
                        relative_path: result.relative_path,
                        path_kind,
                        content_hash: Some(content_hash),
                        last_seen_revision: Some(last_seen_revision),
                    });
                }
            }
            FsApplyResultKind::DeleteSuccess | FsApplyResultKind::ForgetSuccess => {
                ops.push(MirrorStateBatchOp::DeleteEntry {
                    relative_path: result.relative_path,
                });
            }
            FsApplyResultKind::LocalPathBlocked { message } => {
                ops.push(MirrorStateBatchOp::RecordConflict {
                    relative_path: result.relative_path,
                    kind: ConflictKind::IncomingSharedPathBlocked,
                    details: message,
                });
            }
            FsApplyResultKind::NotMaterialized { message, .. }
            | FsApplyResultKind::Error { message } => {
                ops.push(MirrorStateBatchOp::RecordConflict {
                    relative_path: result.relative_path,
                    kind: ConflictKind::FileSystemApplyError,
                    details: message,
                });
            }
        }
    }

    for conflict in new_conflicts {
        ops.push(MirrorStateBatchOp::RecordConflict {
            relative_path: conflict.relative_path,
            kind: conflict.kind,
            details: conflict.details,
        });
    }

    ops
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mirror_state::{MirrorStateStore, PathKind, SyncConflict};
    use crate::sync::apply::FsApplyResult;
    use crate::sync::name_policy::NameMappingReason;

    #[tokio::test]
    async fn collect_sync_batch_ops_maps_results_and_conflicts_in_order() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = MirrorStateStore::load(dir.path().join("mirror_state.sqlite3"))
            .await
            .expect("load store");

        store
            .upsert_entry(
                "share-1",
                "old.txt",
                PathKind::Mirrored,
                Some("hash-old"),
                Some("rev-0"),
            )
            .await
            .expect("seed old.txt");
        store
            .upsert_entry(
                "share-1",
                "deleted.txt",
                PathKind::Mirrored,
                Some("hash-del"),
                Some("rev-0"),
            )
            .await
            .expect("seed deleted.txt");
        store
            .upsert_entry(
                "share-1",
                "forgotten.txt",
                PathKind::Available,
                Some("hash-fgt"),
                Some("rev-0"),
            )
            .await
            .expect("seed forgotten.txt");

        let results = vec![
            FsApplyResult {
                relative_path: "new.txt".to_string(),
                kind: FsApplyResultKind::Success {
                    path_kind: PathKind::Mirrored,
                    content_hash: Some("hash-new".to_string()),
                    last_seen_revision: Some("rev-1".to_string()),
                    renamed_from: Some("old.txt".to_string()),
                },
            },
            FsApplyResult {
                relative_path: "same.txt".to_string(),
                kind: FsApplyResultKind::Success {
                    path_kind: PathKind::Mirrored,
                    content_hash: Some("hash-same".to_string()),
                    last_seen_revision: Some("rev-1".to_string()),
                    renamed_from: Some("same.txt".to_string()),
                },
            },
            FsApplyResult {
                relative_path: "no-meta.txt".to_string(),
                kind: FsApplyResultKind::Success {
                    path_kind: PathKind::Mirrored,
                    content_hash: None,
                    last_seen_revision: Some("rev-1".to_string()),
                    renamed_from: None,
                },
            },
            FsApplyResult {
                relative_path: "deleted.txt".to_string(),
                kind: FsApplyResultKind::DeleteSuccess,
            },
            FsApplyResult {
                relative_path: "forgotten.txt".to_string(),
                kind: FsApplyResultKind::ForgetSuccess,
            },
            FsApplyResult {
                relative_path: "symlink.txt".to_string(),
                kind: FsApplyResultKind::NotMaterialized {
                    reason: NameMappingReason::ContainmentRefused,
                    message: "symlink refused".to_string(),
                },
            },
            FsApplyResult {
                relative_path: "ioerr.txt".to_string(),
                kind: FsApplyResultKind::Error {
                    message: "disk full".to_string(),
                },
            },
            FsApplyResult {
                relative_path: "raced.txt".to_string(),
                kind: FsApplyResultKind::LocalPathBlocked {
                    message: "Local-only file blocks incoming shared path: raced.txt".to_string(),
                },
            },
        ];

        let new_conflicts = vec![SyncConflict {
            share_id: "share-1".to_string(),
            relative_path: "blocked.txt".to_string(),
            kind: ConflictKind::IncomingSharedPathBlocked,
            details: "local extra blocks incoming".to_string(),
        }];

        let ops = collect_sync_batch_ops(results, new_conflicts);
        assert_eq!(
            ops,
            vec![
                MirrorStateBatchOp::DeleteEntry {
                    relative_path: "old.txt".to_string(),
                },
                MirrorStateBatchOp::UpsertEntry {
                    relative_path: "new.txt".to_string(),
                    path_kind: PathKind::Mirrored,
                    content_hash: Some("hash-new".to_string()),
                    last_seen_revision: Some("rev-1".to_string()),
                },
                MirrorStateBatchOp::UpsertEntry {
                    relative_path: "same.txt".to_string(),
                    path_kind: PathKind::Mirrored,
                    content_hash: Some("hash-same".to_string()),
                    last_seen_revision: Some("rev-1".to_string()),
                },
                MirrorStateBatchOp::DeleteEntry {
                    relative_path: "deleted.txt".to_string(),
                },
                MirrorStateBatchOp::DeleteEntry {
                    relative_path: "forgotten.txt".to_string(),
                },
                MirrorStateBatchOp::RecordConflict {
                    relative_path: "symlink.txt".to_string(),
                    kind: ConflictKind::FileSystemApplyError,
                    details: "symlink refused".to_string(),
                },
                MirrorStateBatchOp::RecordConflict {
                    relative_path: "ioerr.txt".to_string(),
                    kind: ConflictKind::FileSystemApplyError,
                    details: "disk full".to_string(),
                },
                MirrorStateBatchOp::RecordConflict {
                    relative_path: "raced.txt".to_string(),
                    kind: ConflictKind::IncomingSharedPathBlocked,
                    details: "Local-only file blocks incoming shared path: raced.txt".to_string(),
                },
                MirrorStateBatchOp::RecordConflict {
                    relative_path: "blocked.txt".to_string(),
                    kind: ConflictKind::IncomingSharedPathBlocked,
                    details: "local extra blocks incoming".to_string(),
                },
            ]
        );

        store
            .apply_batch("share-1", ops)
            .await
            .expect("apply mapped ops");

        assert!(
            store
                .get_entry("share-1", "old.txt")
                .await
                .expect("get old.txt")
                .is_none()
        );
        assert!(
            store
                .get_entry("share-1", "deleted.txt")
                .await
                .expect("get deleted.txt")
                .is_none()
        );
        assert!(
            store
                .get_entry("share-1", "forgotten.txt")
                .await
                .expect("get forgotten.txt")
                .is_none()
        );
        assert!(
            store
                .get_entry("share-1", "no-meta.txt")
                .await
                .expect("get no-meta.txt")
                .is_none()
        );
        assert_eq!(
            store
                .get_entry("share-1", "new.txt")
                .await
                .expect("get new.txt")
                .expect("new.txt present")
                .content_hash
                .as_deref(),
            Some("hash-new")
        );
        assert_eq!(
            store
                .get_entry("share-1", "same.txt")
                .await
                .expect("get same.txt")
                .expect("same.txt present")
                .content_hash
                .as_deref(),
            Some("hash-same")
        );

        let conflicts = store
            .list_active_conflicts("share-1")
            .await
            .expect("list conflicts");
        assert_eq!(conflicts.len(), 4);
        assert_eq!(conflicts[0].relative_path, "blocked.txt");
        assert_eq!(conflicts[0].kind, ConflictKind::IncomingSharedPathBlocked);
        assert_eq!(conflicts[1].relative_path, "ioerr.txt");
        assert_eq!(conflicts[1].kind, ConflictKind::FileSystemApplyError);
        assert_eq!(conflicts[2].relative_path, "raced.txt");
        assert_eq!(conflicts[2].kind, ConflictKind::IncomingSharedPathBlocked);
        assert_eq!(conflicts[3].relative_path, "symlink.txt");
        assert_eq!(conflicts[3].kind, ConflictKind::FileSystemApplyError);
    }
}
