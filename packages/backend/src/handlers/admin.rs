//! Admin-only endpoints.

use std::sync::Arc;

use axum::{Json, extract::State};

use crate::AppState;
use crate::error::AppError;
use crate::services::compaction;
use crate::store::event_store::CompactionStats;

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
