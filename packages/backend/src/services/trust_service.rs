//! Trust service: business logic for per-space directional trust management.
//!
//! Manages outgoing trust grants (what this node grants to other peers).
//! No HTTP types — accepts `&AppState` and returns domain `Result<T, AppError>`.

use std::collections::BTreeSet;
use std::collections::HashSet;

use crate::AppState;
use crate::domain::trust_reducer::{TrustCaps, TrustEvent, TrustState, is_wildcard_space};
use crate::error::AppError;
use crate::store::event_emitter;
use utoipa::ToSchema;

/// Read access: the peer may learn about the Space and download its content from us.
fn read_caps() -> TrustCaps {
    TrustCaps {
        can_discover: true,
        can_sync_from: true,
    }
}

fn stream_id(granter_node_id: &str, grantee_node_id: &str) -> String {
    format!("trust:{granter_node_id}:{grantee_node_id}")
}

fn pair_id(granter_node_id: &str, grantee_node_id: &str) -> String {
    format!("{granter_node_id}:{grantee_node_id}")
}

fn validate_grantee(grantee_node_id: &str) -> Result<(), AppError> {
    if grantee_node_id.is_empty() {
        return Err(AppError::bad_request("granteeNodeId is required"));
    }
    Ok(())
}

fn validate_space_id(space_id: &str) -> Result<(), AppError> {
    if space_id.is_empty() {
        return Err(AppError::bad_request("spaceId is required"));
    }
    if is_wildcard_space(space_id) {
        return Err(AppError::bad_request(
            "spaceId must name one Space; \"*\" is not a trust grant",
        ));
    }
    Ok(())
}

async fn load_state(state: &AppState, grantee_node_id: &str) -> Result<TrustState, AppError> {
    let row = state
        .ticket_store
        .load_trust_state_cache(&stream_id(&state.our_node_id, grantee_node_id))
        .await
        .map_err(|e| AppError::internal(e.to_string()))?;
    Ok(row
        .map(|cached| cached.state)
        .unwrap_or_else(TrustState::empty))
}

/// What one grant request produced, so the caller can report it.
pub struct GrantOutcome {
    /// Set when the request issued a bundle.
    pub bundle_id: Option<String>,
    /// The exact Space list the request named, in request order.
    pub space_ids: Vec<String>,
    pub created: usize,
    pub updated: usize,
}

/// Create or update a trust grant for a specific peer + space.
pub async fn grant_trust(
    state: &AppState,
    grantee_node_id: &str,
    space_id: &str,
    capabilities: TrustCaps,
) -> Result<GrantOutcome, AppError> {
    validate_grantee(grantee_node_id)?;
    validate_space_id(space_id)?;

    let granter = &state.our_node_id;
    let existing = load_state(state, grantee_node_id).await?;
    let pair = pair_id(granter, grantee_node_id);

    let event = if existing.grants.contains_key(space_id) {
        event_emitter::trust_event(
            &pair,
            TrustEvent::SpaceTrustUpdated {
                granter_node_id: granter.clone(),
                grantee_node_id: grantee_node_id.to_string(),
                space_id: space_id.to_string(),
                capabilities,
            },
        )
    } else {
        event_emitter::trust_event(
            &pair,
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

    let created = existing.grants.contains_key(space_id);
    Ok(GrantOutcome {
        bundle_id: None,
        space_ids: vec![space_id.to_string()],
        created: usize::from(!created),
        updated: usize::from(created),
    })
}

/// Grant one peer access to an explicit list of Spaces as one bundle.
///
/// The request is all-or-nothing: a list naming an empty, wildcard, duplicated or unknown Space
/// is refused before anything is written, so the recorded scope always equals the confirmed one.
/// Every edge carries the bundle id and the full list in its own event.
pub async fn grant_bundle(
    state: &AppState,
    grantee_node_id: &str,
    space_ids: &[String],
    capabilities: TrustCaps,
) -> Result<GrantOutcome, AppError> {
    validate_grantee(grantee_node_id)?;
    if space_ids.is_empty() {
        return Err(AppError::bad_request(
            "spaceIds must name at least one Space",
        ));
    }

    let mut seen = BTreeSet::new();
    for space_id in space_ids {
        validate_space_id(space_id)?;
        if !seen.insert(space_id.as_str()) {
            return Err(AppError::bad_request(format!(
                "spaceIds lists {space_id} more than once"
            )));
        }
    }

    let held: HashSet<String> = crate::services::share_service::list_spaces(state)
        .await
        .into_iter()
        .map(|space| space.id.to_string())
        .collect();
    for space_id in space_ids {
        if !held.contains(space_id) {
            return Err(AppError::bad_request(format!(
                "spaceId {space_id} is not a Space this node holds"
            )));
        }
    }

    let granter = &state.our_node_id;
    let existing = load_state(state, grantee_node_id).await?;
    let bundle_id = uuid::Uuid::new_v4().to_string();
    let pair = pair_id(granter, grantee_node_id);

    let mut events = Vec::with_capacity(space_ids.len());
    let mut created = 0;
    let mut updated = 0;
    for space_id in space_ids {
        if existing.grants.contains_key(space_id) {
            updated += 1;
        } else {
            created += 1;
        }
        events.push(event_emitter::trust_event(
            &pair,
            TrustEvent::BundleTrustGranted {
                granter_node_id: granter.clone(),
                grantee_node_id: grantee_node_id.to_string(),
                space_id: space_id.clone(),
                capabilities: capabilities.clone(),
                bundle_id: bundle_id.clone(),
                bundle_spaces: space_ids.to_vec(),
            },
        ));
    }

    event_emitter::emit_strict(&state.ticket_store, &events)
        .await
        .map_err(|e| AppError::internal(e.to_string()))?;

    Ok(GrantOutcome {
        bundle_id: Some(bundle_id),
        space_ids: space_ids.to_vec(),
        created,
        updated,
    })
}

/// Revoke a trust grant for a specific peer + space.
pub async fn revoke_trust(
    state: &AppState,
    grantee_node_id: &str,
    space_id: &str,
) -> Result<bool, AppError> {
    validate_grantee(grantee_node_id)?;
    validate_space_id(space_id)?;

    let granter = &state.our_node_id;
    let existing = load_state(state, grantee_node_id).await?;

    if !existing.grants.contains_key(space_id) {
        return Ok(false);
    }

    let event = event_emitter::trust_event(
        pair_id(granter, grantee_node_id),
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

/// Revoke every edge one bundle created for a peer, and nothing else.
pub async fn revoke_bundle(
    state: &AppState,
    grantee_node_id: &str,
    bundle_id: &str,
) -> Result<usize, AppError> {
    validate_grantee(grantee_node_id)?;
    if bundle_id.trim().is_empty() {
        return Err(AppError::bad_request("bundleId is required"));
    }

    let existing = load_state(state, grantee_node_id).await?;
    let spaces = existing.spaces_in_bundle(bundle_id);
    if spaces.is_empty() {
        return Ok(0);
    }

    let granter = &state.our_node_id;
    let events: Vec<_> = spaces
        .iter()
        .map(|space_id| {
            event_emitter::trust_event(
                pair_id(granter, grantee_node_id),
                TrustEvent::SpaceTrustRevoked {
                    granter_node_id: granter.clone(),
                    grantee_node_id: grantee_node_id.to_string(),
                    space_id: space_id.clone(),
                },
            )
        })
        .collect();

    event_emitter::emit_strict(&state.ticket_store, &events)
        .await
        .map_err(|e| AppError::internal(e.to_string()))?;

    Ok(spaces.len())
}

/// Set whether Spaces created later are granted to this peer automatically.
pub async fn set_new_space_default(
    state: &AppState,
    grantee_node_id: &str,
    include_in_new_spaces: bool,
) -> Result<(), AppError> {
    validate_grantee(grantee_node_id)?;

    let granter = &state.our_node_id;
    let event = event_emitter::trust_event(
        pair_id(granter, grantee_node_id),
        TrustEvent::NewSpaceDefaultSet {
            granter_node_id: granter.clone(),
            grantee_node_id: grantee_node_id.to_string(),
            include_in_new_spaces,
        },
    );

    event_emitter::emit_strict(&state.ticket_store, &[event])
        .await
        .map_err(|e| AppError::internal(e.to_string()))?;

    Ok(())
}

/// Peers whose creation-time default is on.
pub async fn peers_with_new_space_default(state: &AppState) -> Result<Vec<String>, AppError> {
    let pairs = state
        .ticket_store
        .list_trust_grants_from(&state.our_node_id)
        .await
        .map_err(|e| AppError::internal(e.to_string()))?;

    let mut peers: Vec<String> = pairs
        .into_iter()
        .filter(|(_, trust_state)| trust_state.include_in_new_spaces)
        .map(|(grantee_node_id, _)| grantee_node_id)
        .collect();
    peers.sort();
    Ok(peers)
}

/// Grant a Space that was just created to every peer whose creation-time default is on.
///
/// Returns the peers that received an edge, in peer order.
pub async fn grant_new_space_defaults(
    state: &AppState,
    space_id: &str,
) -> Result<Vec<String>, AppError> {
    let peers = peers_with_new_space_default(state).await?;
    if peers.is_empty() {
        return Ok(peers);
    }

    let granter = &state.our_node_id;
    let bundle_id = format!("new-space:{space_id}");
    let events: Vec<_> = peers
        .iter()
        .map(|grantee_node_id| {
            event_emitter::trust_event(
                pair_id(granter, grantee_node_id),
                TrustEvent::BundleTrustGranted {
                    granter_node_id: granter.clone(),
                    grantee_node_id: grantee_node_id.clone(),
                    space_id: space_id.to_string(),
                    capabilities: read_caps(),
                    bundle_id: bundle_id.clone(),
                    bundle_spaces: vec![space_id.to_string()],
                },
            )
        })
        .collect();

    event_emitter::emit_strict(&state.ticket_store, &events)
        .await
        .map_err(|e| AppError::internal(e.to_string()))?;

    Ok(peers)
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
        for (space_id, grant) in &trust_state.grants {
            result.push(OutgoingTrustGrant {
                grantee_node_id: grantee_node_id.clone(),
                space_id: space_id.clone(),
                can_discover: grant.capabilities.can_discover,
                can_sync_from: grant.capabilities.can_sync_from,
                bundle_id: grant.bundle_id.clone(),
            });
        }
    }

    result.sort_by(|left, right| {
        left.grantee_node_id
            .cmp(&right.grantee_node_id)
            .then_with(|| left.space_id.cmp(&right.space_id))
    });
    Ok(result)
}

/// Per-peer view: the Spaces this node granted, the bundle that issued each edge, and the
/// creation-time default.
pub async fn list_peer_trust(state: &AppState) -> Result<Vec<PeerTrustSummary>, AppError> {
    let granter = &state.our_node_id;
    let rows = state
        .ticket_store
        .list_trust_grants_from(granter)
        .await
        .map_err(|e| AppError::internal(e.to_string()))?;

    let mut result: Vec<PeerTrustSummary> = rows
        .into_iter()
        .map(|(grantee_node_id, trust_state)| {
            let mut grants: Vec<PeerTrustEdge> = trust_state
                .grants
                .iter()
                .map(|(space_id, grant)| PeerTrustEdge {
                    space_id: space_id.clone(),
                    can_discover: grant.capabilities.can_discover,
                    can_sync_from: grant.capabilities.can_sync_from,
                    bundle_id: grant.bundle_id.clone(),
                })
                .collect();
            grants.sort_by(|left, right| left.space_id.cmp(&right.space_id));
            PeerTrustSummary {
                grantee_node_id,
                include_in_new_spaces: trust_state.include_in_new_spaces,
                grants,
            }
        })
        .collect();

    result.sort_by(|left, right| left.grantee_node_id.cmp(&right.grantee_node_id));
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

        for (space_id, grant) in &row.state.grants {
            if grant.capabilities.can_discover {
                result.push(DiscoverableEntry {
                    granter_node_id: granter.to_string(),
                    space_id: space_id.clone(),
                    can_sync_from: grant.capabilities.can_sync_from,
                });
            }
        }
    }

    result.sort_by(|left, right| {
        left.granter_node_id
            .cmp(&right.granter_node_id)
            .then_with(|| left.space_id.cmp(&right.space_id))
    });
    Ok(result)
}

// ── Result types ─────────────────────────────────────────────────────────────

#[derive(Debug, Clone, serde::Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct OutgoingTrustGrant {
    pub grantee_node_id: String,
    pub space_id: String,
    pub can_discover: bool,
    pub can_sync_from: bool,
    /// The bundle that issued this edge, when it came from one.
    pub bundle_id: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PeerTrustEdge {
    pub space_id: String,
    pub can_discover: bool,
    pub can_sync_from: bool,
    pub bundle_id: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PeerTrustSummary {
    pub grantee_node_id: String,
    /// Whether Spaces created later are granted to this peer automatically.
    pub include_in_new_spaces: bool,
    pub grants: Vec<PeerTrustEdge>,
}

#[derive(Debug, Clone, serde::Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct DiscoverableEntry {
    pub granter_node_id: String,
    pub space_id: String,
    pub can_sync_from: bool,
}
