//! Share handlers: CRUD, ticket issuance, join, sync progress.

use std::{path::PathBuf, str::FromStr, sync::Arc};

use axum::{Json, extract::State};

use crate::AppState;
use crate::api_types::{
    EntitlementRecord, Share, ShareConflictsQuery, ShareCreateInput, ShareJoinInput,
    ShareRemoveInput, ShareSyncProgressQuery, ShareSyncProgressResponse, ShareTicketInput,
    SyncConflictRecord, TicketResponse, ValidatePathInput, ValidatePathResponse,
};
use crate::error::AppError;
use crate::fs::{RootPathPurpose, validate_root_path};
use crate::services::share_service;
use crate::ticket_policy::TicketStatus;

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
    Json(spaces.into_iter().map(|s| s.to_api_share()).collect())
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
        capability: "Write".to_string(),
    }))
}

#[utoipa::path(
    post,
    path = "/api/shareTicket",
    request_body = ShareTicketInput,
    responses(
        (status = 200, description = "Generated share ticket", body = TicketResponse),
        (status = 400, description = "Bad request", body = ErrorResponse),
        (status = 500, description = "Failed to generate ticket", body = ErrorResponse)
    )
)]
pub async fn share_ticket(
    State(state): State<Arc<AppState>>,
    Json(input): Json<ShareTicketInput>,
) -> Result<Json<TicketResponse>, AppError> {
    let issued = share_service::issue_ticket(
        &state,
        &input.doc_id,
        &input.mode,
        input.expires_at,
        input.constraints,
        input.entitlement_count,
    )
    .await?;

    let raw_ticket = &issued.ticket_string;
    let entitlement_records = issued
        .entitlements
        .into_iter()
        .map(|e| {
            let combined = format!("{raw_ticket}#{}", e.entitlement_id);
            let mut rec = EntitlementRecord::from(e);
            rec.ticket = Some(combined);
            rec
        })
        .collect();

    Ok(Json(TicketResponse {
        id: issued.ticket_id,
        ticket: issued.ticket_string,
        status: TicketStatus::Pending,
        created_at: issued.created_at,
        expires_at: issued.expires_at,
        use_count: 0,
        constraints: issued.constraints,
        constraints_label: issued.constraints_label,
        entitlements: entitlement_records,
    }))
}

#[utoipa::path(
    post,
    path = "/api/shareJoin",
    request_body = ShareJoinInput,
    responses(
        (status = 200, description = "Joined share", body = Share),
        (status = 400, description = "Bad request", body = ErrorResponse),
        (status = 408, description = "Join timed out", body = ErrorResponse)
    )
)]
pub async fn share_join(
    State(state): State<Arc<AppState>>,
    Json(input): Json<ShareJoinInput>,
) -> Result<Json<Share>, AppError> {
    use super::join_pipeline::*;

    // Parse ticket string — supports combined `<DocTicket>#<entitlementId>` format.
    let (raw_ticket, entitlement_id) = if let Some(pos) = input.ticket.rfind('#') {
        let doc_part = &input.ticket[..pos];
        let ent_part = &input.ticket[pos + 1..];
        if !ent_part.is_empty() {
            (doc_part.to_string(), ent_part.to_string())
        } else {
            // Trailing '#' with no entitlement — require explicit field
            let eid = input
                .entitlement_id
                .ok_or_else(|| AppError::bad_request("missing entitlement_id"))?;
            (input.ticket, eid)
        }
    } else {
        let eid = input
            .entitlement_id
            .ok_or_else(|| AppError::bad_request("missing entitlement_id"))?;
        (input.ticket, eid)
    };

    // Step 1: Validate local ticket (if issued by this node)
    let local_ticket = validate_local_ticket(&state, &raw_ticket).await?;

    // Step 2: Validate entitlement (for local tickets)
    let entitlement = if let Some(ref lt) = local_ticket {
        Some(validate_entitlement(&state, &entitlement_id, lt).await?)
    } else {
        None
    };

    // Parse the iroh ticket
    let ticket = iroh_docs::DocTicket::from_str(&raw_ticket)
        .map_err(|_| AppError::bad_request("invalid ticket"))?;
    if ticket.nodes.is_empty() {
        return Err(AppError::bad_request("ticket contains no nodes"));
    }

    // Step 3: Claim entitlement remotely (for foreign tickets)
    if local_ticket.is_none() {
        claim_remote_entitlement(&state, &ticket, &raw_ticket, &entitlement_id).await?;
    }

    // Step 4: Import ticket + start sync
    let imported = import_and_start_sync(&state, ticket).await?;

    // Step 5: Record peer grants
    record_peer_grants(&state, &imported, entitlement.as_ref()).await?;

    // Step 6: Setup root path + watcher/read-sync
    let root_path = setup_root_path(
        state.clone(),
        imported.doc.id(),
        imported.capability,
        input.root_path,
    )
    .await?;

    // Step 7: Consume local ticket
    let consumed_ticket_id = if let Some(ref lt) = local_ticket {
        consume_local_ticket(&state, lt).await?
    } else {
        None
    };

    // Step 8: Finalize — claim entitlement, record joined ticket, activity
    let share = finalize_join(
        &state,
        imported.doc.id(),
        raw_ticket,
        root_path,
        imported.capability,
        consumed_ticket_id,
        entitlement.as_ref(),
    )
    .await?;

    Ok(Json(share))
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
    let purpose = match input.purpose.as_str() {
        "source" => RootPathPurpose::ShareSource,
        "target" => RootPathPurpose::DownloadTarget,
        _ => {
            return Ok(Json(ValidatePathResponse {
                valid: false,
                reason: Some("Invalid purpose".to_string()),
            }));
        }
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
    share_service::remove_share(&state, &input.share_id).await?;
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
                kind: c.kind.as_str().to_owned(),
                details: c.details,
            })
            .collect(),
    ))
}
