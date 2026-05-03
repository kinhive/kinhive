//! Peer service: business logic for peer listing, revocation, and grant management.
//!
//! Extracted from `peer_api.rs` handlers. No HTTP types — accepts `&AppState`
//! and returns domain `Result<T, AppError>`.

use std::str::FromStr;

use crate::AppState;
use crate::activity::ActivityEventKind;
use crate::error::AppError;
use crate::peer_grant_store::GrantCapability;

// ── Domain result types ──────────────────────────────────────────────────────

/// Result of a full peer revocation (all grants + whitelist + trust).
pub struct PeerRevocationResult {
    pub revoked: bool,
    pub grants_removed: usize,
    pub whitelist_removed: bool,
    pub trust_removed: bool,
}

// ── Service functions ────────────────────────────────────────────────────────

/// Fully revoke a peer: remove from trusted peers, revoke all grants, and
/// remove from the auth whitelist.
pub async fn revoke_peer(
    state: &AppState,
    peer_id_str: &str,
) -> Result<PeerRevocationResult, AppError> {
    let peer_id = iroh::EndpointId::from_str(peer_id_str)
        .map_err(|_| AppError::bad_request("invalid peer id"))?;

    let trust_removed = state
        .trusted_peers
        .remove(peer_id)
        .await
        .map_err(|e| AppError::internal(format!("failed to revoke trusted peer: {e}")))?;

    let grants_removed = state
        .ticket_store
        .revoke_peer_grants(peer_id_str)
        .await
        .unwrap_or(0);

    let whitelist_removed = state.auth.revoke(peer_id);
    let revoked = trust_removed || grants_removed > 0 || whitelist_removed;

    if revoked {
        state
            .record_activity(
                ActivityEventKind::PeerRevoked,
                format!("Revoked peer {peer_id_str}"),
                None,
                Some(peer_id_str.to_owned()),
                None,
            )
            .await;
    }

    Ok(PeerRevocationResult {
        revoked,
        grants_removed,
        whitelist_removed,
        trust_removed,
    })
}

/// Revoke a peer's grant for a single share. If the peer has no remaining
/// grants on any share, also remove them from the auth whitelist.
pub async fn revoke_peer_share(
    state: &AppState,
    peer_id_str: &str,
    share_id: &str,
) -> Result<bool, AppError> {
    let removed = state
        .ticket_store
        .revoke_peer_share_grant(peer_id_str, share_id)
        .await
        .map_err(|e| AppError::internal(format!("revoke failed: {e}")))?;

    // If the peer has no remaining grants on any share, also drop them from
    // the QUIC whitelist so the transport layer rejects future connections in
    // Strict mode.
    if removed {
        let remaining = state
            .ticket_store
            .list_grants_for_node(peer_id_str)
            .await
            .unwrap_or_default();
        if remaining.is_empty()
            && let Ok(id) = iroh::EndpointId::from_str(peer_id_str)
        {
            state.auth.revoke(id);
        }
    }

    Ok(removed)
}

/// Update the capability of an existing peer grant.
pub async fn update_peer_grant(
    state: &AppState,
    peer_id: &str,
    share_id: &str,
    capability: GrantCapability,
) -> Result<crate::peer_grant_store::StoredPeerGrant, AppError> {
    state
        .ticket_store
        .update_grant_capability(peer_id, share_id, capability)
        .await
        .map_err(|e| AppError::internal(format!("grant update failed: {e}")))?
        .ok_or_else(|| AppError::not_found("no grant found for this peer and share"))
}
