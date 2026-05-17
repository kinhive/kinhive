//! Trust service: business logic for per-space directional trust management.
//!
//! Manages outgoing trust grants (what this node grants to other peers).
//! No HTTP types — accepts `&AppState` and returns domain `Result<T, AppError>`.

use crate::AppState;
use crate::domain::event_emitter;
use crate::domain::trust_reducer::{TrustCaps, TrustEvent, TrustState};
use crate::error::AppError;
use utoipa::ToSchema;

/// Create or update a trust grant for a specific peer + space.
pub async fn grant_trust(
    state: &AppState,
    grantee_node_id: &str,
    space_id: &str,
    capabilities: TrustCaps,
) -> Result<(), AppError> {
    let granter = &state.our_node_id;

    // Check if a grant already exists for this pair + space.
    let stream_id = format!("trust:{granter}:{grantee_node_id}");
    let existing = state
        .ticket_store
        .load_trust_state_cache(&stream_id)
        .await
        .map_err(|e| AppError::internal(e.to_string()))?;

    let pair_id = format!("{granter}:{grantee_node_id}");

    let event = if existing
        .as_ref()
        .is_some_and(|c| c.state.grants.contains_key(space_id))
    {
        event_emitter::trust_event(
            &pair_id,
            TrustEvent::SpaceTrustUpdated {
                granter_node_id: granter.clone(),
                grantee_node_id: grantee_node_id.to_string(),
                space_id: space_id.to_string(),
                capabilities,
            },
        )
    } else {
        event_emitter::trust_event(
            &pair_id,
            TrustEvent::SpaceTrustGranted {
                granter_node_id: granter.clone(),
                grantee_node_id: grantee_node_id.to_string(),
                space_id: space_id.to_string(),
                capabilities,
            },
        )
    };

    event_emitter::emit_strict(&state.ticket_store, &[event])
        .await
        .map_err(|e| AppError::internal(e.to_string()))?;

    Ok(())
}

/// Revoke a trust grant for a specific peer + space.
pub async fn revoke_trust(
    state: &AppState,
    grantee_node_id: &str,
    space_id: &str,
) -> Result<bool, AppError> {
    let granter = &state.our_node_id;

    // Check if a grant exists.
    let stream_id = format!("trust:{granter}:{grantee_node_id}");
    let existing = state
        .ticket_store
        .load_trust_state_cache(&stream_id)
        .await
        .map_err(|e| AppError::internal(e.to_string()))?;

    let has_grant = existing
        .as_ref()
        .is_some_and(|c| c.state.grants.contains_key(space_id));

    if !has_grant {
        return Ok(false);
    }

    let pair_id = format!("{granter}:{grantee_node_id}");
    let event = event_emitter::trust_event(
        &pair_id,
        TrustEvent::SpaceTrustRevoked {
            granter_node_id: granter.clone(),
            grantee_node_id: grantee_node_id.to_string(),
            space_id: space_id.to_string(),
        },
    );

    event_emitter::emit_strict(&state.ticket_store, &[event])
        .await
        .map_err(|e| AppError::internal(e.to_string()))?;

    Ok(true)
}

/// List all outgoing trust grants from this node.
pub async fn list_outgoing_grants(state: &AppState) -> Result<Vec<OutgoingTrustGrant>, AppError> {
    let granter = &state.our_node_id;
    let grants = state
        .ticket_store
        .list_trust_grants_from(granter)
        .await
        .map_err(|e| AppError::internal(e.to_string()))?;

    let mut result = Vec::new();
    for (grantee_node_id, trust_state) in grants {
        for (space_id, caps) in &trust_state.grants {
            result.push(OutgoingTrustGrant {
                grantee_node_id: grantee_node_id.clone(),
                space_id: space_id.clone(),
                can_discover: caps.can_discover,
                can_sync_from: caps.can_sync_from,
                can_announce_to: caps.can_announce_to,
            });
        }
    }

    Ok(result)
}

/// List peers and spaces that are discoverable to this node
/// (i.e., other peers have granted us `can_discover`).
pub async fn list_discoverable(state: &AppState) -> Result<Vec<DiscoverableEntry>, AppError> {
    let our_node_id = &state.our_node_id;
    let all_trust = state
        .ticket_store
        .list_all_trust_state_cache_rows()
        .await
        .map_err(|e| AppError::internal(e.to_string()))?;

    let mut result = Vec::new();
    for row in all_trust {
        // Parse stream_id: "trust:{granter}:{grantee}"
        let parts: Vec<&str> = row.stream_id.splitn(3, ':').collect();
        if parts.len() != 3 || parts[0] != "trust" {
            continue;
        }
        let granter = parts[1];
        let grantee = parts[2];

        // Only include grants where WE are the grantee.
        if grantee != our_node_id {
            continue;
        }

        for (space_id, caps) in &row.state.grants {
            if caps.can_discover {
                result.push(DiscoverableEntry {
                    granter_node_id: granter.to_string(),
                    space_id: space_id.clone(),
                    can_sync_from: caps.can_sync_from,
                    can_announce_to: caps.can_announce_to,
                });
            }
        }
    }

    Ok(result)
}

/// Build trust announcement payload for a specific peer (what we've granted them).
pub fn build_announcement_for_peer(trust_state: &TrustState) -> Vec<TrustGrantAnnouncement> {
    trust_state
        .grants
        .iter()
        .map(|(space_id, caps)| TrustGrantAnnouncement {
            space_id: space_id.clone(),
            capabilities: caps.clone(),
        })
        .collect()
}

// ── Result types ─────────────────────────────────────────────────────────────

#[derive(Debug, Clone, serde::Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct OutgoingTrustGrant {
    pub grantee_node_id: String,
    pub space_id: String,
    pub can_discover: bool,
    pub can_sync_from: bool,
    pub can_announce_to: bool,
}

#[derive(Debug, Clone, serde::Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct DiscoverableEntry {
    pub granter_node_id: String,
    pub space_id: String,
    pub can_sync_from: bool,
    pub can_announce_to: bool,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrustGrantAnnouncement {
    pub space_id: String,
    pub capabilities: TrustCaps,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrustAnnouncement {
    pub grants: Vec<TrustGrantAnnouncement>,
}
