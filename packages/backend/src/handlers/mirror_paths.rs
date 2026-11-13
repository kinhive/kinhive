//! Read-mirror path handlers: free a mirrored path from disk, and restore it.
//!
//! Freeing keeps the path in the selection: the projection row keeps its
//! content hash and revision under `PathKind::Freed`, the Space's blob store is
//! untouched, and the reconciler plans nothing for the path until a restore
//! flips it back. Restoring materializes the document's current version, which
//! costs no network fetch while the blob is still stored on this node.
//!
//! Spec: specs/sync-reconciliation.md § "Freeing a Mirrored Path" (SYNC-017)

use std::sync::Arc;

use axum::{Json, extract::State};

use crate::AppState;
use crate::api_types::{
    ErrorResponse, FreedEntryRecord, ShareFreePathInput, ShareFreePathResponse,
    ShareRestorePathResponse,
};
use crate::error::AppError;
use crate::services::mirror_free;

#[utoipa::path(
    post,
    path = "/api/shareFreePath",
    request_body = ShareFreePathInput,
    responses(
        (status = 200, description = "The path was freed from disk and stays in the selection", body = ShareFreePathResponse),
        (status = 400, description = "Unsafe relative path", body = ErrorResponse),
        (status = 404, description = "No mirror root for this Space", body = ErrorResponse),
        (status = 409, description = "The Space is write-capable on this node", body = ErrorResponse),
        (status = 500, description = "Failed to free the path", body = ErrorResponse)
    )
)]
pub async fn share_free_path(
    State(state): State<Arc<AppState>>,
    Json(input): Json<ShareFreePathInput>,
) -> Result<Json<ShareFreePathResponse>, AppError> {
    let freed = mirror_free::free_path(&state, &input.share_id, &input.relative_path).await?;

    state
        .record_activity(
            crate::activity::ActivityEventKind::PathFreed,
            format!(
                "Freed '{}' from disk ({} bytes)",
                input.relative_path, freed.freed_bytes
            ),
            Some(input.share_id.clone()),
            None,
            None,
        )
        .await;

    Ok(Json(ShareFreePathResponse {
        share_id: input.share_id,
        relative_path: input.relative_path,
        freed_bytes: freed.freed_bytes,
        blob_retained: freed.blob_retained,
        path_kind: "freed".to_string(),
        note: mirror_free::free_note(freed.freed_bytes, freed.blob_retained),
    }))
}

#[utoipa::path(
    post,
    path = "/api/shareRestorePath",
    request_body = ShareFreePathInput,
    responses(
        (status = 200, description = "The path was materialized again", body = ShareRestorePathResponse),
        (status = 400, description = "Unsafe relative path", body = ErrorResponse),
        (status = 404, description = "No mirror root, or the path is not in this Space's manifest", body = ErrorResponse),
        (status = 409, description = "The owner no longer shares the path, or the root is not writable", body = ErrorResponse),
        (status = 500, description = "Failed to restore the path", body = ErrorResponse)
    )
)]
pub async fn share_restore_path(
    State(state): State<Arc<AppState>>,
    Json(input): Json<ShareFreePathInput>,
) -> Result<Json<ShareRestorePathResponse>, AppError> {
    let restored = mirror_free::restore_path(&state, &input.share_id, &input.relative_path).await?;

    state
        .record_activity(
            crate::activity::ActivityEventKind::PathRestored,
            format!(
                "Restored '{}' to disk ({} bytes)",
                input.relative_path, restored.restored_bytes
            ),
            Some(input.share_id.clone()),
            None,
            None,
        )
        .await;

    Ok(Json(ShareRestorePathResponse {
        share_id: input.share_id,
        relative_path: input.relative_path,
        restored_bytes: restored.restored_bytes,
        fetched_from_network: restored.fetched_from_network,
        path_kind: "mirrored".to_string(),
    }))
}

#[utoipa::path(
    get,
    path = "/api/shares/{id}/freed",
    params(("id" = String, Path, description = "Share id to list freed paths for")),
    responses(
        (status = 200, description = "Mirrored paths removed from disk that stay in the selection", body = [FreedEntryRecord]),
        (status = 500, description = "Failed to list entries", body = ErrorResponse)
    )
)]
pub async fn share_freed(
    State(state): State<Arc<AppState>>,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> Result<Json<Vec<FreedEntryRecord>>, AppError> {
    let rows = state
        .mirror_state
        .list_freed_entries(&id)
        .await
        .map_err(|e| AppError::internal(format!("failed to list freed entries: {e}")))?;

    Ok(Json(
        rows.into_iter()
            .map(|entry| FreedEntryRecord {
                share_id: entry.share_id,
                relative_path: entry.relative_path,
                content_hash: entry.content_hash,
                last_seen_revision: entry.last_seen_revision,
            })
            .collect(),
    ))
}
