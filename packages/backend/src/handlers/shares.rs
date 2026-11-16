//! Share handlers: CRUD, ticket issuance, join, sync progress.

use std::{path::PathBuf, sync::Arc};

use axum::{Json, extract::State};

use crate::AppState;
use crate::api_types::{
    AvailableEntryRecord, BulkConflictResolveInput, BulkConflictResolveResponse, CompatEntryRecord,
    ConflictResolveInput, ConflictResolveResponse, PathPurpose, Share, ShareConflictsQuery,
    ShareCreateInput, ShareRemoveInput, ShareSyncProgressQuery, ShareSyncProgressResponse,
    SyncConflictRecord, ValidatePathInput, ValidatePathResponse,
};
use crate::error::AppError;
use crate::fs::{RootPathPurpose, validate_root_path};
use crate::handlers::peer_api::ShareCapability;
use crate::services::share_service;

use crate::api_types::ErrorResponse;

// ── Doc-reading helpers (delegated to share_service) ─────────────────────────

/// Low-level metadata helper (used at startup before AppState is built).
pub use share_service::read_meta;

// Re-export sync functions used by lib.rs and join_pipeline.
pub(crate) use share_service::start_bidirectional_sync;
pub use share_service::start_read_sync_background;

// ── Handler implementations ──────────────────────────────────────────────────

#[utoipa::path(
    get,
    path = "/api/sharesList",
    responses((status = 200, description = "List all shares", body = [Share]))
)]
pub async fn shares_list(State(state): State<Arc<AppState>>) -> Json<Vec<Share>> {
    let spaces = share_service::list_spaces(&state).await;
    Json(spaces.into_iter().map(Share::from).collect())
}

#[utoipa::path(
    get,
    path = "/api/shareSyncProgress",
    params(("shareId" = String, Query, description = "Share id to fetch sync progress for")),
    responses(
        (status = 200, description = "Sync progress for share", body = ShareSyncProgressResponse),
        (status = 404, description = "No sync progress found", body = ErrorResponse)
    )
)]
pub async fn share_sync_progress(
    State(state): State<Arc<AppState>>,
    axum::extract::Query(query): axum::extract::Query<ShareSyncProgressQuery>,
) -> Result<Json<ShareSyncProgressResponse>, AppError> {
    let progress = state
        .read_sync
        .get_progress(&query.share_id)
        .await
        .ok_or_else(|| AppError::not_found("progress not found"))?;

    Ok(Json(ShareSyncProgressResponse {
        share_id: progress.share_id,
        phase: progress.phase,
        processed_items: progress.processed_items,
        total_items: progress.total_items,
        updated_at: chrono::DateTime::<chrono::Utc>::from(progress.updated_at).to_rfc3339(),
        message: progress.message,
        is_error: progress.is_error,
    }))
}

#[utoipa::path(
    post,
    path = "/api/shareCreate",
    request_body = ShareCreateInput,
    responses(
        (status = 200, description = "Created share", body = Share),
        (status = 400, description = "Bad request", body = ErrorResponse)
    )
)]
pub async fn share_create(
    State(state): State<Arc<AppState>>,
    Json(input): Json<ShareCreateInput>,
) -> Result<Json<Share>, AppError> {
    let created = share_service::create_share(state, input.name, input.root_path).await?;
    Ok(Json(Share {
        id: created.id.to_string(),
        name: Some(created.name),
        created_at: Some(created.created_at),
        root_path: created.root_path,
        capability: ShareCapability::Write,
        auto_granted_peers: Some(created.auto_granted_peers),
    }))
}

#[utoipa::path(
    post,
    path = "/api/validatePath",
    request_body = ValidatePathInput,
    responses(
        (status = 200, description = "Path validation result", body = ValidatePathResponse),
        (status = 400, description = "Bad request", body = ErrorResponse)
    )
)]
pub async fn validate_path(
    Json(input): Json<ValidatePathInput>,
) -> Result<Json<ValidatePathResponse>, AppError> {
    let purpose = match input.purpose {
        PathPurpose::Source => RootPathPurpose::ShareSource,
        PathPurpose::Target => RootPathPurpose::DownloadTarget,
    };

    match validate_root_path(PathBuf::from(&input.root_path).as_path(), purpose) {
        Ok(_) => Ok(Json(ValidatePathResponse {
            valid: true,
            reason: None,
        })),
        Err(err) => Ok(Json(ValidatePathResponse {
            valid: false,
            reason: Some(err.to_string()),
        })),
    }
}

#[utoipa::path(
    post,
    path = "/api/shareRemove",
    request_body = ShareRemoveInput,
    responses(
        (status = 200, description = "Share removed successfully", body = serde_json::Value),
        (status = 404, description = "Share not found", body = ErrorResponse)
    )
)]
pub async fn share_remove(
    State(state): State<Arc<AppState>>,
    Json(input): Json<ShareRemoveInput>,
) -> Result<Json<serde_json::Value>, AppError> {
    share_service::remove_share(&state, &input.share_id, input.purge).await?;
    Ok(Json(serde_json::json!({})))
}

#[utoipa::path(
    get,
    path = "/api/shareConflicts",
    params(("shareId" = String, Query, description = "Share id to list conflicts for")),
    responses(
        (status = 200, description = "Active sync conflicts", body = [SyncConflictRecord]),
        (status = 500, description = "Failed to list conflicts", body = ErrorResponse)
    )
)]
pub async fn share_conflicts(
    State(state): State<Arc<AppState>>,
    axum::extract::Query(query): axum::extract::Query<ShareConflictsQuery>,
) -> Result<Json<Vec<SyncConflictRecord>>, AppError> {
    let conflicts = state
        .mirror_state
        .list_active_conflicts(&query.share_id)
        .await
        .map_err(|e| AppError::internal(format!("failed to list conflicts: {e}")))?;

    Ok(Json(
        conflicts
            .into_iter()
            .map(|c| SyncConflictRecord {
                share_id: c.share_id,
                relative_path: c.relative_path,
                kind: c.kind,
                details: c.details,
                created_at: sqlite_timestamp_to_rfc3339(&c.created_at),
                updated_at: sqlite_timestamp_to_rfc3339(&c.updated_at),
            })
            .collect(),
    ))
}

/// Renders a SQLite `CURRENT_TIMESTAMP` value (UTC) as RFC 3339, passing
/// unrecognized values through unchanged.
fn sqlite_timestamp_to_rfc3339(raw: &str) -> String {
    chrono::NaiveDateTime::parse_from_str(raw, "%Y-%m-%d %H:%M:%S")
        .map(|timestamp| {
            chrono::DateTime::<chrono::Utc>::from_naive_utc_and_offset(timestamp, chrono::Utc)
                .to_rfc3339()
        })
        .unwrap_or_else(|_| raw.to_string())
}

#[utoipa::path(
    get,
    path = "/api/shares/{id}/available",
    params(("id" = String, Path, description = "Share id to list available paths for")),
    responses(
        (status = 200, description = "Shared paths held as metadata only, not downloaded", body = [AvailableEntryRecord]),
        (status = 500, description = "Failed to list entries", body = ErrorResponse)
    )
)]
pub async fn share_available(
    State(state): State<Arc<AppState>>,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> Result<Json<Vec<AvailableEntryRecord>>, AppError> {
    let rows = state
        .mirror_state
        .list_available_entries(&id)
        .await
        .map_err(|e| AppError::internal(format!("failed to list available entries: {e}")))?;

    Ok(Json(
        rows.into_iter()
            .map(|entry| AvailableEntryRecord {
                share_id: entry.share_id,
                relative_path: entry.relative_path,
                content_hash: entry.content_hash,
                last_seen_revision: entry.last_seen_revision,
            })
            .collect(),
    ))
}

#[utoipa::path(
    get,
    path = "/api/shares/{id}/compat",
    params(("id" = String, Path, description = "Share id to list compatibility entries for")),
    responses(
        (status = 200, description = "Cross-OS compatibility list for the share", body = [CompatEntryRecord]),
        (status = 500, description = "Failed to list entries", body = ErrorResponse)
    )
)]
pub async fn share_compat(
    State(state): State<Arc<AppState>>,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> Result<Json<Vec<CompatEntryRecord>>, AppError> {
    let rows =
        state.mirror_state.list_name_map(&id).await.map_err(|e| {
            AppError::internal(format!("failed to list compatibility entries: {e}"))
        })?;

    Ok(Json(
        rows.into_iter()
            .map(|entry| CompatEntryRecord {
                share_id: id.clone(),
                not_materialized: entry.local_path.is_none(),
                wire_path: entry.wire_display(),
                local_path: entry.local_display(),
                reason: entry.reason,
            })
            .collect(),
    ))
}

#[utoipa::path(
    post,
    path = "/api/conflicts/resolve",
    request_body = ConflictResolveInput,
    responses(
        (status = 200, description = "Conflict resolved", body = ConflictResolveResponse),
        (status = 400, description = "Invalid strategy or conflict not found", body = ErrorResponse),
        (status = 500, description = "Resolution failed", body = ErrorResponse)
    )
)]
pub async fn conflict_resolve(
    State(state): State<Arc<AppState>>,
    Json(input): Json<ConflictResolveInput>,
) -> Result<Json<ConflictResolveResponse>, AppError> {
    share_service::resolve_conflict(
        &state,
        &input.share_id,
        &input.relative_path,
        input.kind,
        input.strategy,
    )
    .await
}

#[utoipa::path(
    post,
    path = "/api/conflicts/resolve-all",
    request_body = BulkConflictResolveInput,
    responses(
        (status = 200, description = "All conflicts resolved", body = BulkConflictResolveResponse),
        (status = 500, description = "Resolution failed", body = ErrorResponse)
    )
)]
pub async fn conflict_resolve_all(
    State(state): State<Arc<AppState>>,
    Json(input): Json<BulkConflictResolveInput>,
) -> Result<Json<BulkConflictResolveResponse>, AppError> {
    share_service::resolve_all_conflicts(&state, &input.share_id, input.strategy).await
}
