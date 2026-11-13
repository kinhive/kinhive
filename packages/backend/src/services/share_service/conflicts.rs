//! Sync conflict resolution strategies and the remote-content write path.

use std::path::Path;
use std::str::FromStr;

use axum::Json;
use iroh_docs::store::Query;

use crate::AppState;
use crate::activity::ActivityEventKind;
use crate::api_types::BulkConflictResolveResponse;
use crate::api_types::ConflictResolveResponse;
use crate::api_types::ConflictResolveStrategy;
use crate::error::AppError;
use crate::mirror_state::ConflictKind;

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
