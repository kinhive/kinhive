//! Invite handlers: create and redeem Space Invites.

use std::sync::Arc;

use axum::{Json, extract::State};

use crate::AppState;
use crate::api_types::{
    ErrorResponse, InviteCreateInput, InviteCreateResponse, InviteListItem, InviteListQuery,
    InviteRedeemInput, Share,
};
use crate::error::AppError;
use crate::services::invite_service;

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

#[utoipa::path(
    get,
    path = "/api/invites/list",
    params(("spaceId" = String, Query, description = "Space ID to list invites for")),
    responses(
        (status = 200, description = "List of invites for the space", body = [InviteListItem]),
        (status = 400, description = "Bad request", body = ErrorResponse),
        (status = 500, description = "Internal error", body = ErrorResponse)
    )
)]
pub async fn invite_list(
    State(state): State<Arc<AppState>>,
    axum::extract::Query(query): axum::extract::Query<InviteListQuery>,
) -> Result<Json<Vec<InviteListItem>>, AppError> {
    let tickets = state
        .ticket_store
        .list_projected_issued_tickets()
        .await
        .map_err(|e| AppError::internal(format!("failed to list tickets: {e}")))?;

    let mut items = Vec::new();
    for ticket in tickets.into_iter().filter(|t| t.share_id == query.space_id) {
        let ents = state
            .ticket_store
            .projected_entitlements_for_ticket(&ticket.id)
            .await
            .map_err(|e| AppError::internal(format!("failed to list entitlements: {e}")))?;
        for ent in ents {
            items.push(InviteListItem {
                entitlement_id: ent.entitlement_id,
                status: format!("{:?}", ent.status),
                created_at: ent.created_at,
                expires_at: ent.expires_at,
            });
        }
    }

    Ok(Json(items))
}

#[utoipa::path(
    post,
    path = "/api/invites/redeem",
    request_body = InviteRedeemInput,
    responses(
        (status = 200, description = "Joined share", body = Share),
        (status = 400, description = "Bad request", body = ErrorResponse),
        (status = 403, description = "Forbidden", body = ErrorResponse),
        (status = 500, description = "Internal error", body = ErrorResponse)
    )
)]
pub async fn invite_redeem(
    State(state): State<Arc<AppState>>,
    Json(input): Json<InviteRedeemInput>,
) -> Result<Json<Share>, AppError> {
    let share = invite_service::redeem_invite(&state, &input.invite, input.root_path).await?;
    Ok(Json(share))
}
