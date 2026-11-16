//! Trust management HTTP handlers.
//!
//! Thin adapters for `trust_service` — manage outgoing trust grants
//! and query discoverable peers/spaces.

use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use serde::Deserialize;
use utoipa::ToSchema;

use crate::AppState;
use crate::domain::trust_reducer::TrustCaps;
use crate::error::AppError;
use crate::services::trust_service;

// ── Request types ────────────────────────────────────────────────────────────

/// Grant one peer access to one Space (`spaceId`) or to an explicit list (`spaceIds`).
///
/// Exactly one of the two forms is required; the list form issues a bundle.
#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TrustGrantInput {
    pub grantee_node_id: String,
    /// Single-Space form.
    #[serde(default)]
    pub space_id: Option<String>,
    /// Bundle form: the exact Space list being confirmed.
    #[serde(default)]
    pub space_ids: Vec<String>,
    #[serde(default)]
    pub can_discover: bool,
    #[serde(default)]
    pub can_sync_from: bool,
}

/// Revoke one edge (`spaceId`) or every edge a bundle created (`bundleId`).
#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TrustRevokeInput {
    pub grantee_node_id: String,
    #[serde(default)]
    pub space_id: Option<String>,
    #[serde(default)]
    pub bundle_id: Option<String>,
}

/// Whether Spaces created later are granted to this peer automatically.
#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TrustNewSpaceDefaultInput {
    pub grantee_node_id: String,
    pub include_in_new_spaces: bool,
}

// ── Response types ───────────────────────────────────────────────────────────

#[derive(serde::Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TrustGrantResponse {
    pub ok: bool,
    /// Set when the request issued a bundle.
    pub bundle_id: Option<String>,
    /// The exact Space list the request named, in request order.
    pub space_ids: Vec<String>,
    /// Edges that did not exist before this request.
    pub grants_created: usize,
    /// Edges that already existed and were re-granted.
    pub grants_updated: usize,
}

#[derive(serde::Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TrustRevokeResponse {
    pub ok: bool,
    /// Whether at least one grant was present and removed.
    pub revoked: bool,
    /// Number of edges removed.
    pub revoked_count: usize,
}

#[derive(serde::Serialize, ToSchema)]
pub struct TrustNewSpaceDefaultResponse {
    pub ok: bool,
}

// ── Handlers ─────────────────────────────────────────────────────────────────

/// Create or update a trust grant for one Space, or one edge per Space in a bundle.
#[utoipa::path(
    post,
    path = "/api/trust/grant",
    request_body = TrustGrantInput,
    responses(
        (status = 200, description = "Trust grant(s) created or updated", body = TrustGrantResponse),
        (status = 400, description = "Invalid input")
    )
)]
pub async fn trust_grant(
    State(state): State<Arc<AppState>>,
    Json(input): Json<TrustGrantInput>,
) -> Result<Json<TrustGrantResponse>, AppError> {
    let caps = TrustCaps {
        can_discover: input.can_discover,
        can_sync_from: input.can_sync_from,
    };

    let outcome = match (input.space_id, input.space_ids.is_empty()) {
        (Some(space_id), true) => {
            trust_service::grant_trust(&state, &input.grantee_node_id, &space_id, caps).await?
        }
        (None, false) => {
            trust_service::grant_bundle(&state, &input.grantee_node_id, &input.space_ids, caps)
                .await?
        }
        (Some(_), false) => {
            return Err(AppError::bad_request(
                "send either spaceId or spaceIds, not both",
            ));
        }
        (None, true) => {
            return Err(AppError::bad_request("spaceId or spaceIds is required"));
        }
    };

    Ok(Json(TrustGrantResponse {
        ok: true,
        bundle_id: outcome.bundle_id,
        space_ids: outcome.space_ids,
        grants_created: outcome.created,
        grants_updated: outcome.updated,
    }))
}

/// Revoke one edge, or every edge a bundle created.
#[utoipa::path(
    delete,
    path = "/api/trust/grant",
    request_body = TrustRevokeInput,
    responses(
        (status = 200, description = "Trust grant revoked or not found", body = TrustRevokeResponse),
        (status = 400, description = "Invalid input")
    )
)]
pub async fn trust_revoke(
    State(state): State<Arc<AppState>>,
    Json(input): Json<TrustRevokeInput>,
) -> Result<Json<TrustRevokeResponse>, AppError> {
    let revoked_count = match (input.space_id, input.bundle_id) {
        (Some(space_id), None) => usize::from(
            trust_service::revoke_trust(&state, &input.grantee_node_id, &space_id).await?,
        ),
        (None, Some(bundle_id)) => {
            trust_service::revoke_bundle(&state, &input.grantee_node_id, &bundle_id).await?
        }
        (Some(_), Some(_)) => {
            return Err(AppError::bad_request(
                "send either spaceId or bundleId, not both",
            ));
        }
        (None, None) => {
            return Err(AppError::bad_request("spaceId or bundleId is required"));
        }
    };

    Ok(Json(TrustRevokeResponse {
        ok: true,
        revoked: revoked_count > 0,
        revoked_count,
    }))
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

/// Per-peer view of what this node granted: the Spaces, the bundle behind each edge, and the
/// creation-time default.
#[utoipa::path(
    get,
    path = "/api/trust/peers",
    responses(
        (status = 200, description = "Per-peer trust summary", body = [trust_service::PeerTrustSummary])
    )
)]
pub async fn trust_peers(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<trust_service::PeerTrustSummary>>, AppError> {
    let peers = trust_service::list_peer_trust(&state).await?;
    Ok(Json(peers))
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

/// Set whether Spaces created later are granted to this peer automatically.
#[utoipa::path(
    post,
    path = "/api/trust/new-space-default",
    request_body = TrustNewSpaceDefaultInput,
    responses(
        (status = 200, description = "Creation-time default stored", body = TrustNewSpaceDefaultResponse),
        (status = 400, description = "Invalid input")
    )
)]
pub async fn trust_new_space_default(
    State(state): State<Arc<AppState>>,
    Json(input): Json<TrustNewSpaceDefaultInput>,
) -> Result<Json<TrustNewSpaceDefaultResponse>, AppError> {
    trust_service::set_new_space_default(
        &state,
        &input.grantee_node_id,
        input.include_in_new_spaces,
    )
    .await?;
    Ok(Json(TrustNewSpaceDefaultResponse { ok: true }))
}
