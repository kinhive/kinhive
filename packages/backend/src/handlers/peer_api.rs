use std::str::FromStr;

use axum::{Json, extract::State};

use crate::api_types::SyncPhase;
use crate::error::AppError;
use crate::services::peer_service;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::{AppState, peer_grant_store::GrantCapability};

#[derive(Debug, Serialize, Deserialize, ToSchema, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum ConnectionPath {
    Unknown,
    Direct,
    Relay,
}

#[derive(Serialize, Deserialize, ToSchema, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum SyncState {
    Idle,
    Syncing,
    Completed,
    Error,
}

#[derive(Serialize, Deserialize, ToSchema, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum TransferDirection {
    Idle,
    Upload,
    Download,
    Bidirectional,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PeerSessionResponse {
    pub peer_id: String,
    pub share_count: usize,
    pub connection_path: ConnectionPath,
    pub sync_state: SyncState,
    pub transfer_direction: TransferDirection,
    /// Per-space trust capabilities for this peer.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub trust_grants: Vec<SpaceTrustInfo>,
    /// The name this node gives the device. Local display state, absent until
    /// the operator names it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
}

/// Per-space trust capabilities granted by a peer.
#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SpaceTrustInfo {
    pub space_id: String,
    pub can_discover: bool,
    pub can_sync_from: bool,
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PeerRevokeInput {
    pub peer_id: String,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PeerRevokeResponse {
    pub peer_id: String,
    pub revoked: bool,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SharePeerResponse {
    pub peer_id: String,
    pub capability: ShareCapability,
    pub connection_path: ConnectionPath,
    pub sync_state: SyncState,
    pub transfer_direction: TransferDirection,
    /// The name this node gives the device. Local display state, absent until
    /// the operator names it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PeerLabelInput {
    pub peer_id: String,
    /// The name to store, or `null` to clear it.
    pub label: Option<String>,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PeerLabelResponse {
    pub peer_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ShareCapability {
    Read,
    Write,
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SharePeersQuery {
    pub share_id: String,
}

/// Classify a peer's transport from the path an established connection has
/// selected for application data (iroh 1.4 path selection).
fn classify_selected_path(is_relay: bool, is_ip: bool) -> Option<ConnectionPath> {
    match (is_relay, is_ip) {
        (true, _) => Some(ConnectionPath::Relay),
        (false, true) => Some(ConnectionPath::Direct),
        _ => None,
    }
}

/// Classify a peer's transport from open (active) transport addresses.
fn classify_active_addrs(saw_direct: bool, saw_relay: bool) -> ConnectionPath {
    match (saw_direct, saw_relay) {
        (false, false) => ConnectionPath::Unknown,
        // Path selection transmits over an open direct path in preference to
        // relay, so direct addresses win when both are open.
        (true, _) => ConnectionPath::Direct,
        (false, true) => ConnectionPath::Relay,
    }
}

fn infer_connection_path_from_remote_info(
    remote_info: Option<iroh::endpoint::RemoteInfo>,
) -> ConnectionPath {
    let Some(info) = remote_info else {
        return ConnectionPath::Unknown;
    };

    let mut saw_direct = false;
    let mut saw_relay = false;
    for addr in info.addrs() {
        if !matches!(addr.usage(), iroh::endpoint::TransportAddrUsage::Active) {
            continue;
        }
        if addr.addr().is_relay() {
            saw_relay = true;
        }
        if addr.addr().is_ip() {
            saw_direct = true;
        }
    }

    classify_active_addrs(saw_direct, saw_relay)
}

fn infer_connection_path_from_live_connections(
    state: &AppState,
    endpoint_id: Option<&iroh::EndpointId>,
) -> Option<ConnectionPath> {
    let id = endpoint_id?;
    state
        .auth
        .live_connections(id)
        .into_iter()
        .find_map(|conn| {
            conn.paths()
                .iter()
                .find(|path| path.is_selected())
                .and_then(|path| classify_selected_path(path.is_relay(), path.is_ip()))
        })
}

/// Report the transport to a peer: the selected path of a live connection when
/// one exists, otherwise the peer's last known active addresses.
fn infer_connection_path(
    state: &AppState,
    endpoint_id: Option<&iroh::EndpointId>,
    remote_info: Option<iroh::endpoint::RemoteInfo>,
) -> ConnectionPath {
    infer_connection_path_from_live_connections(state, endpoint_id)
        .unwrap_or_else(|| infer_connection_path_from_remote_info(remote_info))
}

fn infer_transfer_direction_from_capabilities(
    capabilities: &[GrantCapability],
) -> TransferDirection {
    let has_read = capabilities
        .iter()
        .any(|c| matches!(c, GrantCapability::Read));
    let has_write = capabilities
        .iter()
        .any(|c| matches!(c, GrantCapability::Write));

    match (has_read, has_write) {
        (false, false) => TransferDirection::Idle,
        (true, false) => TransferDirection::Upload,
        (false, true) => TransferDirection::Download,
        (true, true) => TransferDirection::Bidirectional,
    }
}

async fn infer_sync_state(state: &AppState, share_ids: &[String]) -> SyncState {
    let mut saw_completed = false;

    for share_id in share_ids {
        let Some(progress) = state.read_sync.get_progress(share_id).await else {
            continue;
        };

        if progress.is_error {
            return SyncState::Error;
        }
        if progress.phase == SyncPhase::Completed {
            saw_completed = true;
            continue;
        }

        return SyncState::Syncing;
    }

    if saw_completed {
        SyncState::Completed
    } else {
        SyncState::Idle
    }
}

#[utoipa::path(
    get,
    path = "/api/peers",
    responses((status = 200, description = "Known peers and current session metadata", body = [PeerSessionResponse]))
)]
pub async fn peers_list(
    State(state): State<std::sync::Arc<AppState>>,
) -> Json<Vec<PeerSessionResponse>> {
    let mut peers: Vec<PeerSessionResponse> = Vec::new();
    let trusted_peers = crate::services::peer_service::list_peers_with_grants(&state)
        .await
        .unwrap_or_default();
    for peer_id in trusted_peers {
        let endpoint_id = iroh::EndpointId::from_str(&peer_id).ok();
        let remote_info = match endpoint_id {
            Some(id) => state.endpoint.remote_info(id).await,
            None => None,
        };
        let connection_path = infer_connection_path(&state, endpoint_id.as_ref(), remote_info);

        let grants = state
            .ticket_store
            .projected_peer_grants_for_node(&peer_id)
            .await
            .unwrap_or_default();
        let capabilities: Vec<GrantCapability> =
            grants.iter().map(|grant| grant.capability).collect();
        let share_ids: Vec<String> = grants.iter().map(|grant| grant.share_id.clone()).collect();

        let sync_state = infer_sync_state(&state, &share_ids).await;
        let transfer_direction = infer_transfer_direction_from_capabilities(&capabilities);
        // A label read that fails leaves the row unnamed; it must not blank
        // the whole device list.
        let display_name = peer_service::peer_label(&state, &peer_id)
            .await
            .unwrap_or_default();

        // Collect per-space trust grants from this peer → us.
        let our_node_id = state.our_node_id.clone();
        let trust_grants = match state
            .ticket_store
            .load_trust_state_cache(&format!("trust:{peer_id}:{our_node_id}"))
            .await
        {
            Ok(Some(cached)) => cached
                .state
                .grants
                .into_iter()
                .map(|(space_id, grant)| SpaceTrustInfo {
                    space_id,
                    can_discover: grant.capabilities.can_discover,
                    can_sync_from: grant.capabilities.can_sync_from,
                })
                .collect(),
            _ => Vec::new(),
        };

        peers.push(PeerSessionResponse {
            share_count: share_ids.len(),
            peer_id,
            connection_path,
            sync_state,
            transfer_direction,
            trust_grants,
            display_name,
        });
    }

    peers.sort_by(|a, b| a.peer_id.cmp(&b.peer_id));
    Json(peers)
}

#[utoipa::path(
    post,
    path = "/api/peers/revoke",
    request_body = PeerRevokeInput,
    responses(
        (status = 200, description = "Revoked peer and removed grants", body = PeerRevokeResponse),
        (status = 400, description = "Invalid peer id", body = serde_json::Value)
    )
)]
pub async fn peer_revoke(
    State(state): State<std::sync::Arc<AppState>>,
    Json(input): Json<PeerRevokeInput>,
) -> Result<Json<PeerRevokeResponse>, AppError> {
    let result = peer_service::revoke_peer(&state, &input.peer_id).await?;
    Ok(Json(PeerRevokeResponse {
        peer_id: input.peer_id,
        revoked: result.revoked,
    }))
}

#[utoipa::path(
    get,
    path = "/api/sharePeers",
    params(("shareId" = String, Query, description = "Share id to list granted peers for")),
    responses(
        (status = 200, description = "Peers with access grants for the share", body = [SharePeerResponse]),
        (status = 400, description = "Invalid share id", body = serde_json::Value)
    )
)]
pub async fn share_peers(
    State(state): State<std::sync::Arc<AppState>>,
    axum::extract::Query(query): axum::extract::Query<SharePeersQuery>,
) -> Result<Json<Vec<SharePeerResponse>>, AppError> {
    // Validate share_id format.
    let _share_id = crate::domain::space::SpaceId::from_str(&query.share_id)
        .map_err(|_| AppError::bad_request("invalid share id"))?;

    let share_progress = state.read_sync.get_progress(&query.share_id).await;
    let sync_state = match share_progress {
        Some(ref progress) if progress.is_error => SyncState::Error,
        Some(ref progress) if progress.phase == SyncPhase::Completed => SyncState::Completed,
        Some(_) => SyncState::Syncing,
        None => SyncState::Idle,
    };

    let grants = state
        .ticket_store
        .projected_peer_grants_for_share(&query.share_id)
        .await
        .unwrap_or_default();
    let mut peers: Vec<SharePeerResponse> = Vec::with_capacity(grants.len());
    for grant in grants {
        let endpoint_id = iroh::EndpointId::from_str(&grant.node_id).ok();
        let remote_info = match endpoint_id {
            Some(id) => state.endpoint.remote_info(id).await,
            None => None,
        };
        let connection_path = infer_connection_path(&state, endpoint_id.as_ref(), remote_info);
        let transfer_direction = match grant.capability {
            GrantCapability::Read => TransferDirection::Upload,
            GrantCapability::Write => TransferDirection::Download,
        };
        let display_name = peer_service::peer_label(&state, &grant.node_id)
            .await
            .unwrap_or_default();
        peers.push(SharePeerResponse {
            peer_id: grant.node_id,
            capability: match grant.capability {
                GrantCapability::Read => ShareCapability::Read,
                GrantCapability::Write => ShareCapability::Write,
            },
            connection_path,
            sync_state,
            transfer_direction,
            display_name,
        });
    }

    peers.sort_by(|a, b| a.peer_id.cmp(&b.peer_id));
    Ok(Json(peers))
}

// ── Peer grant management ────────────────────────────────────────────────────

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PeerGrantUpdateInput {
    pub peer_id: String,
    pub share_id: String,
    pub capability: ShareCapability,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PeerGrantResponse {
    pub peer_id: String,
    pub share_id: String,
    pub capability: ShareCapability,
    pub updated_at: String,
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PeerShareRevokeInput {
    pub peer_id: String,
    pub share_id: String,
}

#[utoipa::path(
    post,
    path = "/api/peers/grant",
    request_body = PeerGrantUpdateInput,
    responses(
        (status = 200, description = "Grant updated", body = PeerGrantResponse),
        (status = 404, description = "No existing grant for this peer+share", body = serde_json::Value)
    )
)]
pub async fn peer_grant_update(
    State(state): State<std::sync::Arc<AppState>>,
    Json(input): Json<PeerGrantUpdateInput>,
) -> Result<Json<PeerGrantResponse>, AppError> {
    let cap = match input.capability {
        ShareCapability::Read => GrantCapability::Read,
        ShareCapability::Write => GrantCapability::Write,
    };

    let updated =
        peer_service::update_peer_grant(&state, &input.peer_id, &input.share_id, cap).await?;

    Ok(Json(PeerGrantResponse {
        peer_id: updated.node_id,
        share_id: updated.share_id,
        capability: match updated.capability {
            GrantCapability::Read => ShareCapability::Read,
            GrantCapability::Write => ShareCapability::Write,
        },
        updated_at: updated.updated_at,
    }))
}

#[utoipa::path(
    post,
    path = "/api/peers/label",
    request_body = PeerLabelInput,
    responses(
        (status = 200, description = "Label stored for the device", body = PeerLabelResponse),
        (status = 400, description = "Invalid peer id or label", body = serde_json::Value)
    )
)]
pub async fn peer_label(
    State(state): State<std::sync::Arc<AppState>>,
    Json(input): Json<PeerLabelInput>,
) -> Result<Json<PeerLabelResponse>, AppError> {
    let display_name = peer_service::set_peer_label(&state, &input.peer_id, input.label).await?;
    Ok(Json(PeerLabelResponse {
        peer_id: input.peer_id,
        display_name,
    }))
}

#[utoipa::path(
    post,
    path = "/api/peers/revokeShare",
    request_body = PeerShareRevokeInput,
    responses(
        (status = 200, description = "Grant revoked for share", body = PeerRevokeResponse),
        (status = 400, description = "Invalid peer id", body = serde_json::Value)
    )
)]
pub async fn peer_share_revoke(
    State(state): State<std::sync::Arc<AppState>>,
    Json(input): Json<PeerShareRevokeInput>,
) -> Result<Json<PeerRevokeResponse>, AppError> {
    let removed = peer_service::revoke_peer_share(&state, &input.peer_id, &input.share_id).await?;

    Ok(Json(PeerRevokeResponse {
        peer_id: input.peer_id,
        revoked: removed,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Spec: specs/endpoint-runtime.md § "Connection Path Reporting"
    #[test]
    fn selected_relay_path_reports_relay() {
        assert_eq!(
            classify_selected_path(true, false),
            Some(ConnectionPath::Relay)
        );
    }

    /// Spec: specs/endpoint-runtime.md § "Connection Path Reporting"
    #[test]
    fn selected_direct_path_reports_direct() {
        assert_eq!(
            classify_selected_path(false, true),
            Some(ConnectionPath::Direct)
        );
    }

    /// Spec: specs/endpoint-runtime.md § "Connection Path Reporting"
    #[test]
    fn selected_custom_path_is_not_classified() {
        assert_eq!(classify_selected_path(false, false), None);
    }

    /// Spec: specs/endpoint-runtime.md § "Connection Path Reporting"
    #[test]
    fn active_direct_addresses_win_over_relay() {
        assert_eq!(classify_active_addrs(true, true), ConnectionPath::Direct);
        assert_eq!(classify_active_addrs(true, false), ConnectionPath::Direct);
    }

    /// Spec: specs/endpoint-runtime.md § "Connection Path Reporting"
    #[test]
    fn active_relay_only_addresses_report_relay() {
        assert_eq!(classify_active_addrs(false, true), ConnectionPath::Relay);
    }

    /// Spec: specs/endpoint-runtime.md § "Connection Path Reporting"
    #[test]
    fn no_active_addresses_report_unknown() {
        assert_eq!(classify_active_addrs(false, false), ConnectionPath::Unknown);
    }
}
