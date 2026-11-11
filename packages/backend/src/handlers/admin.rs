//! Admin-only endpoints.

use std::sync::Arc;

use axum::{Json, extract::State};

use crate::AppState;
use crate::error::AppError;
use crate::services::compaction;
use crate::services::invite_retention;
use crate::store::event_store::{CompactionStats, InvitePruneStats};

/// Trigger an immediate expired-invite-link prune pass.
#[utoipa::path(
    post,
    path = "/api/admin/prune-invites",
    responses(
        (status = 200, description = "Invite prune stats", body = InvitePruneStats),
        (status = 500, description = "Prune failed", body = crate::api_types::ErrorResponse)
    )
)]
pub async fn prune_invites_now(
    State(state): State<Arc<AppState>>,
) -> Result<Json<InvitePruneStats>, AppError> {
    let stats = invite_retention::prune_expired_pending_links(
        &state.ticket_store,
        state.config.invite_link_retention_days,
    )
    .await?;
    Ok(Json(stats))
}

/// Trigger an immediate event-stream compaction pass.
#[utoipa::path(
    post,
    path = "/api/admin/compact",
    responses(
        (status = 200, description = "Compaction stats", body = CompactionStats),
        (status = 500, description = "Compaction failed", body = crate::api_types::ErrorResponse)
    )
)]
pub async fn compact_now(
    State(state): State<Arc<AppState>>,
) -> Result<Json<CompactionStats>, AppError> {
    let stats = compaction::run_compaction(
        &state.ticket_store,
        state.config.event_stream_retention_days,
    )
    .await?;
    Ok(Json(stats))
}
