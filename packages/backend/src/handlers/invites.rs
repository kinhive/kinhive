//! Invite handlers: create and redeem Space Invites.

use std::sync::Arc;

use axum::{Json, extract::State};

use crate::AppState;
use crate::api_types::{InviteCreateInput, InviteCreateResponse};
use crate::error::AppError;
use crate::services::invite_service;

use crate::api_types::ErrorResponse;

#[utoipa::path(
    post,
    path = "/api/invites/create",
    request_body = InviteCreateInput,
    responses(
        (status = 200, description = "Created invite", body = InviteCreateResponse),
        (status = 400, description = "Bad request", body = ErrorResponse),
        (status = 500, description = "Internal error", body = ErrorResponse)
    )
)]
pub async fn invite_create(
    State(state): State<Arc<AppState>>,
    Json(input): Json<InviteCreateInput>,
) -> Result<Json<InviteCreateResponse>, AppError> {
    let created =
        invite_service::create_invite(&state, &input.space_id, input.expires_at, input.constraints)
            .await?;

    Ok(Json(InviteCreateResponse {
        invite: created.invite_string,
        entitlement_id: created.entitlement_id,
        created_at: created.created_at,
        expires_at: created.expires_at,
    }))
}
