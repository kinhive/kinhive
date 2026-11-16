//! Trust management HTTP handlers.
//!
//! Thin adapters for `trust_service` — manage outgoing trust grants
//! and query discoverable peers/spaces.

use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::AppState;
use crate::domain::trust_reducer::{TrustCaps, is_wildcard_space};
use crate::error::AppError;
use crate::services::trust_service;

// ── Request types ────────────────────────────────────────────────────────────

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TrustGrantInput {
    pub grantee_node_id: String,
    pub space_id: String,
    #[serde(default)]
    pub can_discover: bool,
    #[serde(default)]
    pub can_sync_from: bool,
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TrustRevokeInput {
    pub grantee_node_id: String,
    pub space_id: String,
}

// ── Response types ───────────────────────────────────────────────────────────

#[derive(Serialize, ToSchema)]
pub struct TrustGrantResponse {
    pub ok: bool,
}

#[derive(Serialize, ToSchema)]
pub struct TrustRevokeResponse {
    pub ok: bool,
    /// Whether a grant was actually present and removed.
    pub revoked: bool,
}

// ── Handlers ─────────────────────────────────────────────────────────────────

/// Create or update a trust grant for a specific peer + space.
#[utoipa::path(
    post,
    path = "/api/trust/grant",
    request_body = TrustGrantInput,
    responses(
        (status = 200, description = "Trust grant created or updated", body = TrustGrantResponse),
        (status = 400, description = "Invalid input")
    )
)]
pub async fn trust_grant(
    State(state): State<Arc<AppState>>,
    Json(input): Json<TrustGrantInput>,
) -> Result<Json<TrustGrantResponse>, AppError> {
    if input.grantee_node_id.is_empty() {
        return Err(AppError::bad_request("granteeNodeId is required"));
    }
    if input.space_id.is_empty() {
        return Err(AppError::bad_request("spaceId is required"));
    }
    if is_wildcard_space(&input.space_id) {
        return Err(AppError::bad_request(
            "spaceId must name one Space; \"*\" is not a trust grant",
        ));
    }

    let caps = TrustCaps {
        can_discover: input.can_discover,
        can_sync_from: input.can_sync_from,
    };

    trust_service::grant_trust(&state, &input.grantee_node_id, &input.space_id, caps).await?;

    Ok(Json(TrustGrantResponse { ok: true }))
}

/// Revoke a trust grant for a specific peer + space.
#[utoipa::path(
    delete,
    path = "/api/trust/grant",
    request_body = TrustRevokeInput,
    responses(
        (status = 200, description = "Trust grant revoked or not found", body = TrustRevokeResponse),
    )
)]
pub async fn trust_revoke(
    State(state): State<Arc<AppState>>,
    Json(input): Json<TrustRevokeInput>,
) -> Result<Json<TrustRevokeResponse>, AppError> {
    let revoked =
        trust_service::revoke_trust(&state, &input.grantee_node_id, &input.space_id).await?;

    Ok(Json(TrustRevokeResponse { ok: true, revoked }))
}

/// List all outgoing trust grants from this node.
#[utoipa::path(
    get,
    path = "/api/trust/grants",
    responses(
        (status = 200, description = "List of outgoing trust grants", body = [trust_service::OutgoingTrustGrant])
    )
)]
pub async fn trust_grants_list(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<trust_service::OutgoingTrustGrant>>, AppError> {
    let grants = trust_service::list_outgoing_grants(&state).await?;
    Ok(Json(grants))
}

/// List peers and spaces discoverable to this node.
#[utoipa::path(
    get,
    path = "/api/trust/discoverable",
    responses(
        (status = 200, description = "List of discoverable peers and spaces", body = [trust_service::DiscoverableEntry])
    )
)]
pub async fn trust_discoverable(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<trust_service::DiscoverableEntry>>, AppError> {
    let entries = trust_service::list_discoverable(&state).await?;
    Ok(Json(entries))
}
