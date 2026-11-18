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

fn validate_trust_id(value: &str, field: &str) -> Result<(), AppError> {
    if value.trim().is_empty() {
        return Err(AppError::bad_request(format!("{field} is required")));
    }
    if value
        .chars()
        .any(|ch| ch == ':' || ch.is_whitespace() || ch.is_control())
    {
        return Err(AppError::bad_request(format!(
            "{field} must not contain ':', whitespace, or control characters"
        )));
    }
    Ok(())
}

fn validate_grantee(grantee_node_id: &str) -> Result<(), AppError> {
    validate_trust_id(grantee_node_id, "granteeNodeId")
}

fn validate_space_id(space_id: &str) -> Result<(), AppError> {
    if space_id.trim().is_empty() {
        return Err(AppError::bad_request("spaceId is required"));
    }
    if is_wildcard_space(space_id) {
        return Err(AppError::bad_request(
            "spaceId must name one Space; \"*\" is not a trust grant",
        ));
    }
    validate_trust_id(space_id, "spaceId")
}

fn validate_bundle_id(bundle_id: &str) -> Result<(), AppError> {
    if bundle_id.trim().is_empty() {
        return Err(AppError::bad_request("bundleId is required"));
    }
    if bundle_id
        .chars()
        .any(|ch| ch.is_whitespace() || ch.is_control())
    {
        return Err(AppError::bad_request(
            "bundleId must not contain whitespace or control characters",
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
    validate_bundle_id(bundle_id)?;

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
    validate_space_id(space_id)?;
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
        if parts.len() != 3
            || parts[0] != "trust"
            || parts[1].is_empty()
            || parts[2].is_empty()
            || parts[2].contains(':')
        {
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    const HEX_64: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    const BLANK_INPUTS: &[&str] = &["", "   ", "\t", "\n"];
    const DELIMITER_AND_CONTROL_INPUTS: &[&str] =
        &[":", "a:b", "a b", "a\tb", "a\nb", "a\rb", "a\0b", "a\x1bb"];

    fn assert_bad_request<T>(res: Result<T, AppError>, expected_substr: &str) {
        match res {
            Err(AppError::BadRequest(msg)) => assert!(
                msg.contains(expected_substr),
                "expected BadRequest containing {expected_substr:?}, got {msg:?}"
            ),
            Err(other) => panic!("expected Err(AppError::BadRequest(_)), got Err({other:?})"),
            Ok(_) => panic!("expected Err(AppError::BadRequest(_)), got Ok(_)"),
        }
    }

    async fn start_test_state() -> (tempfile::TempDir, crate::ServerHandles, Arc<AppState>) {
        let dir = tempfile::tempdir().expect("create temp dir");
        let auth_hook = crate::auth::AuthHook::new();
        let endpoint = iroh::Endpoint::builder(iroh::endpoint::presets::N0)
            .relay_mode(iroh::RelayMode::Disabled)
            .hooks(auth_hook.clone())
            .bind()
            .await
            .expect("bind offline test endpoint");
        let (_app, handles, state) =
            crate::startup::create_app_from_endpoint(dir.path().to_path_buf(), auth_hook, endpoint)
                .await
                .expect("create offline test app");
        (dir, handles, state)
    }

    /// Spec: specs/authorization.md § "Trust API Contract" [TRUST-001]
    #[test]
    fn validate_grantee_accepts_synthetic_and_hex_ids() {
        for valid in ["peer-abc", "peer_1", HEX_64] {
            assert!(
                validate_grantee(valid).is_ok(),
                "expected grantee {valid:?} to be accepted"
            );
        }
    }

    /// Spec: specs/authorization.md § "Trust API Contract" [TRUST-001]
    #[test]
    fn validate_grantee_rejects_empty_delimiter_whitespace_and_control() {
        for blank in BLANK_INPUTS {
            assert_bad_request(validate_grantee(blank), "granteeNodeId is required");
        }
        for invalid in DELIMITER_AND_CONTROL_INPUTS {
            assert_bad_request(validate_grantee(invalid), "granteeNodeId must not contain");
        }
    }

    /// Spec: specs/authorization.md § "Trust API Contract" [TRUST-001]
    #[test]
    fn validate_space_id_accepts_synthetic_and_hex_ids() {
        for valid in ["space-1", "space_legacy", HEX_64] {
            assert!(
                validate_space_id(valid).is_ok(),
                "expected spaceId {valid:?} to be accepted"
            );
        }
    }

    /// Spec: specs/authorization.md § "Trust API Contract" [TRUST-005]
    #[test]
    fn validate_space_id_rejects_empty_wildcard_delimiter_whitespace_and_control() {
        for blank in BLANK_INPUTS {
            assert_bad_request(validate_space_id(blank), "spaceId is required");
        }
        assert_bad_request(validate_space_id("*"), "one Space");
        for invalid in DELIMITER_AND_CONTROL_INPUTS {
            assert_bad_request(validate_space_id(invalid), "spaceId must not contain");
        }
    }

    /// Spec: specs/authorization.md § "Trust API Contract" [TRUST-008]
    #[test]
    fn validate_bundle_id_allows_colon_and_rejects_empty_whitespace_or_control() {
        for valid in [
            "new-space:space-1",
            &format!("new-space:{HEX_64}"),
            "550e8400-e29b-41d4-a716-446655440000",
        ] {
            assert!(
                validate_bundle_id(valid).is_ok(),
                "expected bundleId {valid:?} to be accepted"
            );
        }
        for blank in BLANK_INPUTS {
            assert_bad_request(validate_bundle_id(blank), "bundleId is required");
        }
        for invalid in ["a b", "a\tb", "a\nb", "a\rb", "a\0b", "a\x1bb"] {
            assert_bad_request(validate_bundle_id(invalid), "bundleId must not contain");
        }
    }

    /// Spec: specs/authorization.md § "Trust API Contract" [TRUST-001, TRUST-005]
    #[tokio::test]
    async fn grant_trust_and_revoke_trust_reject_invalid_ids_without_persisting() {
        let (_dir, handles, state) = start_test_state().await;

        for invalid in BLANK_INPUTS
            .iter()
            .chain(DELIMITER_AND_CONTROL_INPUTS.iter())
        {
            assert_bad_request(
                grant_trust(&state, invalid, "space-1", read_caps()).await,
                "granteeNodeId",
            );
            assert_bad_request(
                revoke_trust(&state, invalid, "space-1").await,
                "granteeNodeId",
            );
            assert_bad_request(
                grant_trust(&state, "peer-abc", invalid, read_caps()).await,
                "spaceId",
            );
            assert_bad_request(revoke_trust(&state, "peer-abc", invalid).await, "spaceId");
        }
        assert_bad_request(
            grant_trust(&state, "peer-abc", "*", read_caps()).await,
            "one Space",
        );
        assert_bad_request(revoke_trust(&state, "peer-abc", "*").await, "one Space");

        assert!(
            list_outgoing_grants(&state)
                .await
                .expect("list grants")
                .is_empty(),
            "invalid grant/revoke requests must not persist any trust grants"
        );

        let outcome = grant_trust(&state, "peer-abc", "space-1", read_caps())
            .await
            .expect("synthetic peer and space ids should succeed");
        assert_eq!(outcome.created, 1);
        assert_eq!(outcome.updated, 0);

        let revoked = revoke_trust(&state, "peer-abc", "space-1")
            .await
            .expect("revoking synthetic grant should succeed");
        assert!(revoked);
        assert!(
            list_outgoing_grants(&state)
                .await
                .expect("list grants after revoke")
                .is_empty()
        );

        handles.close().await;
    }

    /// Spec: specs/authorization.md § "Trust API Contract" [TRUST-007]
    #[tokio::test]
    async fn grant_bundle_rejects_invalid_ids_before_persisting() {
        let (_dir, handles, state) = start_test_state().await;

        let created_space = crate::services::share_service::create_share(
            state.clone(),
            "bundle-space".into(),
            None,
        )
        .await
        .expect("create held space");
        let held_space_id = created_space.id.to_string();

        for invalid in BLANK_INPUTS
            .iter()
            .chain(DELIMITER_AND_CONTROL_INPUTS.iter())
        {
            assert_bad_request(
                grant_bundle(
                    &state,
                    invalid,
                    std::slice::from_ref(&held_space_id),
                    read_caps(),
                )
                .await,
                "granteeNodeId",
            );
            assert_bad_request(
                grant_bundle(
                    &state,
                    "peer-abc",
                    &[held_space_id.clone(), (*invalid).to_string()],
                    read_caps(),
                )
                .await,
                "spaceId",
            );
        }
        assert_bad_request(
            grant_bundle(
                &state,
                "peer-abc",
                &[held_space_id.clone(), "*".to_string()],
                read_caps(),
            )
            .await,
            "one Space",
        );

        assert!(
            list_outgoing_grants(&state)
                .await
                .expect("list grants")
                .is_empty(),
            "rejected bundles must write zero grants"
        );

        let outcome = grant_bundle(&state, "peer-abc", &[held_space_id], read_caps())
            .await
            .expect("valid synthetic grantee and held space should succeed");
        assert_eq!(outcome.created, 1);
        assert!(outcome.bundle_id.is_some());

        handles.close().await;
    }

    /// Spec: specs/authorization.md § "Trust API Contract" [TRUST-002, TRUST-008]
    #[tokio::test]
    async fn new_space_default_and_revoke_bundle_validate_ids_while_allowing_colon_in_bundle_id() {
        let (_dir, handles, state) = start_test_state().await;

        for invalid in BLANK_INPUTS
            .iter()
            .chain(DELIMITER_AND_CONTROL_INPUTS.iter())
        {
            assert_bad_request(
                set_new_space_default(&state, invalid, true).await,
                "granteeNodeId",
            );
            assert_bad_request(grant_new_space_defaults(&state, invalid).await, "spaceId");
        }
        assert_bad_request(grant_new_space_defaults(&state, "*").await, "one Space");
        assert!(
            peers_with_new_space_default(&state)
                .await
                .expect("list defaults")
                .is_empty()
        );

        set_new_space_default(&state, "peer-abc", true)
            .await
            .expect("valid synthetic grantee default should succeed");
        let granted_peers = grant_new_space_defaults(&state, "space-1")
            .await
            .expect("valid synthetic spaceId auto-grant should succeed");
        assert_eq!(granted_peers, vec!["peer-abc".to_string()]);

        let grants = list_outgoing_grants(&state).await.expect("list grants");
        assert_eq!(grants.len(), 1);
        assert_eq!(grants[0].bundle_id.as_deref(), Some("new-space:space-1"));

        for invalid in BLANK_INPUTS
            .iter()
            .chain(DELIMITER_AND_CONTROL_INPUTS.iter())
        {
            assert_bad_request(
                revoke_bundle(&state, invalid, "new-space:space-1").await,
                "granteeNodeId",
            );
        }
        for blank in BLANK_INPUTS {
            assert_bad_request(
                revoke_bundle(&state, "peer-abc", blank).await,
                "bundleId is required",
            );
        }
        for invalid in ["a b", "a\tb", "a\nb", "a\rb", "a\0b", "a\x1bb"] {
            assert_bad_request(
                revoke_bundle(&state, "peer-abc", invalid).await,
                "bundleId must not contain",
            );
        }

        // The "new-space:space-1" edge must survive rejected revocations and then be revoked
        // cleanly by passing the colon-delimited bundleId.
        assert_eq!(
            list_outgoing_grants(&state)
                .await
                .expect("list grants")
                .len(),
            1
        );
        let revoked_count = revoke_bundle(&state, "peer-abc", "new-space:space-1")
            .await
            .expect("revoke_bundle must accept colon in new-space:<space_id>");
        assert_eq!(revoked_count, 1);
        assert!(
            list_outgoing_grants(&state)
                .await
                .expect("list grants after bundle revoke")
                .is_empty()
        );

        handles.close().await;
    }

    /// Spec: specs/authorization.md § "Trust API Contract" [TRUST-004]
    #[tokio::test]
    async fn list_discoverable_skips_malformed_stream_keys() {
        let (_dir, handles, state) = start_test_state().await;
        let our_id = state.our_node_id.clone();

        let malformed_empty_granter = event_emitter::trust_event(
            format!(":{our_id}"),
            TrustEvent::SpaceTrustGranted {
                granter_node_id: String::new(),
                grantee_node_id: our_id.clone(),
                space_id: "space-empty-granter".to_string(),
                capabilities: read_caps(),
            },
        );
        let malformed_empty_grantee = event_emitter::trust_event(
            "peer-granter:",
            TrustEvent::SpaceTrustGranted {
                granter_node_id: "peer-granter".to_string(),
                grantee_node_id: String::new(),
                space_id: "space-empty-grantee".to_string(),
                capabilities: read_caps(),
            },
        );
        let malformed_extra_colon = event_emitter::trust_event(
            format!("peer-granter:extra:{our_id}"),
            TrustEvent::SpaceTrustGranted {
                granter_node_id: "peer-granter".to_string(),
                grantee_node_id: format!("extra:{our_id}"),
                space_id: "space-extra-colon".to_string(),
                capabilities: read_caps(),
            },
        );
        let valid_grant = event_emitter::trust_event(
            format!("peer-granter:{our_id}"),
            TrustEvent::SpaceTrustGranted {
                granter_node_id: "peer-granter".to_string(),
                grantee_node_id: our_id.clone(),
                space_id: "space-valid".to_string(),
                capabilities: read_caps(),
            },
        );

        event_emitter::emit_strict(
            &state.ticket_store,
            &[
                malformed_empty_granter,
                malformed_empty_grantee,
                malformed_extra_colon,
                valid_grant,
            ],
        )
        .await
        .expect("seed trust events");

        let discoverable = list_discoverable(&state)
            .await
            .expect("list discoverable entries");
        assert_eq!(discoverable.len(), 1);
        assert_eq!(discoverable[0].granter_node_id, "peer-granter");
        assert_eq!(discoverable[0].space_id, "space-valid");

        handles.close().await;
    }
}
