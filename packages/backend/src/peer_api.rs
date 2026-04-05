use std::str::FromStr;

use axum::{Json, extract::State, http::StatusCode};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::{AppState, activity::ActivityEventKind, permissions};

#[derive(Serialize, Deserialize, ToSchema, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionPath {
    Unknown,
    Direct,
    Relay,
}

#[derive(Serialize, Deserialize, ToSchema, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SyncState {
    Idle,
    Syncing,
    Completed,
    Error,
}

#[derive(Serialize, Deserialize, ToSchema, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TransferDirection {
    Idle,
    Upload,
    Download,
    Bidirectional,
}

#[derive(Serialize, ToSchema)]
pub struct PeerSessionResponse {
    #[serde(rename = "peerId")]
    pub peer_id: String,
    #[serde(rename = "shareCount")]
    pub share_count: usize,
    #[serde(rename = "connectionPath")]
    pub connection_path: ConnectionPath,
    #[serde(rename = "syncState")]
    pub sync_state: SyncState,
    #[serde(rename = "transferDirection")]
    pub transfer_direction: TransferDirection,
}

#[derive(Deserialize, ToSchema)]
pub struct PeerRevokeInput {
    #[serde(rename = "peerId")]
    pub peer_id: String,
}

#[derive(Serialize, ToSchema)]
pub struct PeerRevokeResponse {
    #[serde(rename = "peerId")]
    pub peer_id: String,
    pub revoked: bool,
}

#[derive(Serialize, ToSchema)]
pub struct SharePeerResponse {
    #[serde(rename = "peerId")]
    pub peer_id: String,
    pub capability: ShareCapability,
    #[serde(rename = "connectionPath")]
    pub connection_path: ConnectionPath,
    #[serde(rename = "syncState")]
    pub sync_state: SyncState,
    #[serde(rename = "transferDirection")]
    pub transfer_direction: TransferDirection,
}

#[derive(Serialize, Deserialize, ToSchema, Clone, Copy, PartialEq, Eq)]
pub enum ShareCapability {
    Read,
    Write,
}

#[derive(Deserialize, ToSchema)]
pub struct SharePeersQuery {
    #[serde(rename = "shareId")]
    pub share_id: String,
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

    match (saw_direct, saw_relay) {
        (true, false) => ConnectionPath::Direct,
        (false, true) => ConnectionPath::Relay,
        _ => ConnectionPath::Unknown,
    }
}

fn infer_transfer_direction_from_capabilities(
    capabilities: &[permissions::Capability],
) -> TransferDirection {
    let has_read = capabilities
        .iter()
        .any(|c| matches!(c, permissions::Capability::Read));
    let has_write = capabilities
        .iter()
        .any(|c| matches!(c, permissions::Capability::Write));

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
        if progress.phase == "completed" {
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
    let share_caps = state.permissions.peer_share_capabilities().await;

    let mut peers: Vec<PeerSessionResponse> = Vec::new();
    for peer_id in state.trusted_peers.ids().await {
        let endpoint_id = iroh::EndpointId::from_str(&peer_id).ok();
        let remote_info = match endpoint_id {
            Some(id) => state.endpoint.remote_info(id).await,
            None => None,
        };
        let connection_path = infer_connection_path_from_remote_info(remote_info);

        let capabilities = share_caps
            .get(&peer_id)
            .map(|entries| entries.iter().map(|(_, c)| *c).collect::<Vec<_>>())
            .unwrap_or_default();
        let share_ids = share_caps
            .get(&peer_id)
            .map(|entries| {
                entries
                    .iter()
                    .map(|(share_id, _)| share_id.clone())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();

        let sync_state = infer_sync_state(&state, &share_ids).await;
        let transfer_direction = infer_transfer_direction_from_capabilities(&capabilities);

        peers.push(PeerSessionResponse {
            share_count: share_ids.len(),
            peer_id,
            connection_path,
            sync_state,
            transfer_direction,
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
) -> Result<Json<PeerRevokeResponse>, (StatusCode, Json<serde_json::Value>)> {
    let peer_id = iroh::EndpointId::from_str(&input.peer_id).map_err(|_| {
        (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": "invalid peer id" })),
        )
    })?;

    let removed_trusted = state.trusted_peers.remove(peer_id).await.map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": format!("failed to revoke trusted peer: {e}") })),
        )
    })?;
    let removed_permissions = state.permissions.revoke_peer(peer_id).await;
    let removed_auth = state.auth.revoke(peer_id);
    let revoked = removed_trusted || removed_permissions || removed_auth;

    if revoked {
        state
            .record_activity(
                ActivityEventKind::PeerRevoked,
                format!("Revoked peer {}", input.peer_id),
                None,
                Some(input.peer_id.clone()),
                None,
            )
            .await;
    }

    Ok(Json(PeerRevokeResponse {
        peer_id: input.peer_id,
        revoked,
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
) -> Result<Json<Vec<SharePeerResponse>>, (StatusCode, Json<serde_json::Value>)> {
    let share_id = iroh_docs::NamespaceId::from_str(&query.share_id).map_err(|_| {
        (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": "invalid share id" })),
        )
    })?;

    let share_progress = state.read_sync.get_progress(&query.share_id).await;
    let sync_state = match share_progress {
        Some(ref progress) if progress.is_error => SyncState::Error,
        Some(ref progress) if progress.phase == "completed" => SyncState::Completed,
        Some(_) => SyncState::Syncing,
        None => SyncState::Idle,
    };

    let grants = state.permissions.peers_for_share(share_id).await;
    let mut peers: Vec<SharePeerResponse> = Vec::with_capacity(grants.len());
    for (peer_id, capability) in grants {
        let endpoint_id = iroh::EndpointId::from_str(&peer_id).ok();
        let remote_info = match endpoint_id {
            Some(id) => state.endpoint.remote_info(id).await,
            None => None,
        };
        let connection_path = infer_connection_path_from_remote_info(remote_info);
        let transfer_direction = match capability {
            permissions::Capability::Read => TransferDirection::Upload,
            permissions::Capability::Write => TransferDirection::Download,
        };
        peers.push(SharePeerResponse {
            peer_id,
            capability: match capability {
                permissions::Capability::Read => ShareCapability::Read,
                permissions::Capability::Write => ShareCapability::Write,
            },
            connection_path,
            sync_state,
            transfer_direction,
        });
    }

    peers.sort_by(|a, b| a.peer_id.cmp(&b.peer_id));
    Ok(Json(peers))
}
