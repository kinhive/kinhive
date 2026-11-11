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
    let edge_capability = match input.edge_capability.as_deref() {
        Some(raw) => Some(raw.parse().map_err(|_| {
            AppError::bad_request(format!(
                "invalid edgeCapability: {raw} (expected Read or Write)"
            ))
        })?),
        None => None,
    };

    let created = invite_service::create_invite(
        &state,
        &input.space_id,
        input.expires_at,
        input.constraints,
        edge_capability,
        input.link_ttl_secs,
    )
    .await?;

    Ok(Json(InviteCreateResponse {
        invite: created.invite_string,
        entitlement_id: created.entitlement_id,
        created_at: created.created_at,
        expires_at: created.expires_at,
        link_expires_at: created.link_expires_at,
        edge_capability: created.edge_capability,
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
    let entitlements = state
        .ticket_store
        .projected_entitlements_for_space(&query.space_id)
        .await
        .map_err(|e| AppError::internal(format!("failed to list entitlements: {e}")))?;

    let items = entitlements
        .into_iter()
        .map(|ent| InviteListItem {
            entitlement_id: ent.entitlement_id,
            status: ent.status,
            created_at: ent.created_at,
            expires_at: ent.expires_at,
            link_expires_at: ent.link_expires_at,
            bound: ent.grantee_node_id.is_some(),
        })
        .collect();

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
