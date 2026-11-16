//! Per-space directional trust model.
//!
//! Trust is **directional, not bilateral**: when Bob grants Carol discoverability
//! on Space X, Carol can find Bob regardless of whether Carol has granted anything
//! to Bob.
//!
//! Spec: specs/authorization.md § "Directional Trust Model"

use std::collections::HashMap;
use std::fmt;

use serde::{Deserialize, Serialize};

use super::reducer::{DomainReducer, ReducerResult};

// ── Trust Capabilities ───────────────────────────────────────────────────────

/// Per-space, per-peer trust capabilities.
///
/// Each field is independent — a peer can be discoverable without also
/// being syncable.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct TrustCaps {
    /// Grantee can learn about granter's existence on this space.
    pub can_discover: bool,
    /// Grantee can download content from granter for this space.
    pub can_sync_from: bool,
}

impl TrustCaps {
    /// No capabilities granted.
    pub fn none() -> Self {
        Self {
            can_discover: false,
            can_sync_from: false,
        }
    }

    /// Whether any capability is granted.
    pub fn has_any(&self) -> bool {
        self.can_discover || self.can_sync_from
    }
}

// ── Trust Grant ──────────────────────────────────────────────────────────────

/// A directional trust grant from one peer to another for a specific space.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrustGrant {
    pub capabilities: TrustCaps,
    /// The bundle that issued this edge; `None` when the edge was granted on its own.
    #[serde(default)]
    pub bundle_id: Option<String>,
}

// ── Trust State ──────────────────────────────────────────────────────────────

/// Materialized trust state for a specific (granter, grantee) pair.
///
/// Stream key: `trust:{granter_node_id}:{grantee_node_id}`
///
/// Tracks per-space grants that the granter has issued to the grantee.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrustState {
    /// Per-space grants: space_id → grant
    pub grants: HashMap<String, TrustGrant>,
    /// Whether Spaces created later are granted to this peer automatically.
    /// Rows and events written before the field existed decode as `false`.
    #[serde(default)]
    pub include_in_new_spaces: bool,
}

/// Whether `space_id` is the wildcard key, which names no Space.
///
/// Trust is per-Space: a grant carrying `"*"` is refused at the API and ignored on replay, so no
/// capability is ever resolved through it.
pub fn is_wildcard_space(space_id: &str) -> bool {
    space_id == "*"
}

impl TrustState {
    pub fn empty() -> Self {
        Self {
            grants: HashMap::new(),
            include_in_new_spaces: false,
        }
    }

    /// Resolve effective capabilities for a specific space.
    ///
    /// Trust is per-Space: the answer is the grant made for exactly this Space, or nothing.
    /// See specs/authorization.md § "Per-Space Independence".
    pub fn effective_caps(&self, space_id: &str) -> TrustCaps {
        if is_wildcard_space(space_id) {
            return TrustCaps::none();
        }
        self.grants
            .get(space_id)
            .map(|grant| grant.capabilities.clone())
            .unwrap_or_else(TrustCaps::none)
    }

    /// The Spaces this peer's access came from one bundle. Sorted, so a revoke can emit a
    /// deterministic event set.
    pub fn spaces_in_bundle(&self, bundle_id: &str) -> Vec<String> {
        let mut spaces: Vec<String> = self
            .grants
            .iter()
            .filter(|(_, grant)| grant.bundle_id.as_deref() == Some(bundle_id))
            .map(|(space_id, _)| space_id.clone())
            .collect();
        spaces.sort();
        spaces
    }

    /// Check if the grantee can discover the granter on a specific space.
    pub fn can_discover(&self, space_id: &str) -> bool {
        self.effective_caps(space_id).can_discover
    }

    /// Check if the grantee can sync from the granter on a specific space.
    pub fn can_sync_from(&self, space_id: &str) -> bool {
        self.effective_caps(space_id).can_sync_from
    }

    /// Whether this peer has any trust relationship.
    pub fn has_any_trust(&self) -> bool {
        self.grants
            .values()
            .any(|grant| grant.capabilities.has_any())
    }
}

// ── Trust Events ─────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum TrustEvent {
    /// A trust grant was created for a peer+space combination.
    SpaceTrustGranted {
        granter_node_id: String,
        grantee_node_id: String,
        space_id: String,
        capabilities: TrustCaps,
    },
    /// An existing trust grant was updated with new capabilities.
    SpaceTrustUpdated {
        granter_node_id: String,
        grantee_node_id: String,
        space_id: String,
        capabilities: TrustCaps,
    },
    /// One edge of a bundle: a grant issued together with others from an explicit Space list.
    ///
    /// The event carries the bundle id and the exact list the owner confirmed, so the recorded
    /// scope of a bundle cannot differ from what was displayed.
    BundleTrustGranted {
        granter_node_id: String,
        grantee_node_id: String,
        space_id: String,
        capabilities: TrustCaps,
        bundle_id: String,
        bundle_spaces: Vec<String>,
    },
    /// Whether Spaces created later are granted to this peer automatically.
    NewSpaceDefaultSet {
        granter_node_id: String,
        grantee_node_id: String,
        include_in_new_spaces: bool,
    },
    /// A trust grant was revoked for a peer+space combination.
    SpaceTrustRevoked {
        granter_node_id: String,
        grantee_node_id: String,
        space_id: String,
    },
    /// Unknown event from a newer protocol version.
    #[serde(other)]
    Unknown,
}

// ── Trust Effects ────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrustEffect {
    /// Record an activity event.
    RecordActivity { kind: String, detail: String },
}

// ── Trust Reducer Error ──────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrustReducerError {
    pub message: String,
}

impl fmt::Display for TrustReducerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "trust reducer error: {}", self.message)
    }
}

impl std::error::Error for TrustReducerError {}

// ── Reducer Implementation ───────────────────────────────────────────────────

pub struct TrustReducer;

impl DomainReducer for TrustReducer {
    type State = TrustState;
    type Event = TrustEvent;
    type Effect = TrustEffect;
    type Error = TrustReducerError;

    fn reduce(
        state: &TrustState,
        event: &TrustEvent,
    ) -> ReducerResult<TrustState, TrustEffect, TrustReducerError> {
        match event {
            TrustEvent::SpaceTrustGranted { space_id, .. } if is_wildcard_space(space_id) => {
                tracing::debug!(space_id, "ignoring grant for the retired wildcard space");
                Ok((state.clone(), vec![]))
            }

            TrustEvent::SpaceTrustGranted {
                space_id,
                capabilities,
                granter_node_id,
                grantee_node_id,
            } => {
                let mut grants = state.grants.clone();
                grants.insert(
                    space_id.clone(),
                    TrustGrant {
                        capabilities: capabilities.clone(),
                        bundle_id: None,
                    },
                );
                Ok((
                    TrustState {
                        grants,
                        include_in_new_spaces: state.include_in_new_spaces,
                    },
                    vec![TrustEffect::RecordActivity {
                        kind: "SpaceTrustGranted".into(),
                        detail: format!(
                            "granter={granter_node_id} grantee={grantee_node_id} space={space_id}"
                        ),
                    }],
                ))
            }

            TrustEvent::SpaceTrustUpdated { space_id, .. } if is_wildcard_space(space_id) => {
                tracing::debug!(space_id, "ignoring update for the retired wildcard space");
                Ok((state.clone(), vec![]))
            }

            TrustEvent::SpaceTrustUpdated {
                space_id,
                capabilities,
                granter_node_id,
                grantee_node_id,
            } => {
                let mut grants = state.grants.clone();
                // Changing capabilities leaves the edge in the bundle that issued it.
                let bundle_id = grants
                    .get(space_id)
                    .and_then(|grant| grant.bundle_id.clone());
                grants.insert(
                    space_id.clone(),
                    TrustGrant {
                        capabilities: capabilities.clone(),
                        bundle_id,
                    },
                );
                Ok((
                    TrustState {
                        grants,
                        include_in_new_spaces: state.include_in_new_spaces,
                    },
                    vec![TrustEffect::RecordActivity {
                        kind: "SpaceTrustUpdated".into(),
                        detail: format!(
                            "granter={granter_node_id} grantee={grantee_node_id} space={space_id}"
                        ),
                    }],
                ))
            }

            TrustEvent::BundleTrustGranted { space_id, .. } if is_wildcard_space(space_id) => {
                tracing::debug!(
                    space_id,
                    "ignoring a bundle edge for the retired wildcard space"
                );
                Ok((state.clone(), vec![]))
            }

            TrustEvent::BundleTrustGranted {
                space_id,
                capabilities,
                bundle_id,
                bundle_spaces,
                granter_node_id,
                grantee_node_id,
            } => {
                let mut grants = state.grants.clone();
                grants.insert(
                    space_id.clone(),
                    TrustGrant {
                        capabilities: capabilities.clone(),
                        bundle_id: Some(bundle_id.clone()),
                    },
                );
                Ok((
                    TrustState {
                        grants,
                        include_in_new_spaces: state.include_in_new_spaces,
                    },
                    vec![TrustEffect::RecordActivity {
                        kind: "BundleTrustGranted".into(),
                        detail: format!(
                            "granter={granter_node_id} grantee={grantee_node_id} space={space_id} bundle={bundle_id} spaces={}",
                            bundle_spaces.join(",")
                        ),
                    }],
                ))
            }

            TrustEvent::NewSpaceDefaultSet {
                granter_node_id,
                grantee_node_id,
                include_in_new_spaces,
            } => Ok((
                TrustState {
                    grants: state.grants.clone(),
                    include_in_new_spaces: *include_in_new_spaces,
                },
                vec![TrustEffect::RecordActivity {
                    kind: "NewSpaceDefaultSet".into(),
                    detail: format!(
                        "granter={granter_node_id} grantee={grantee_node_id} include_in_new_spaces={include_in_new_spaces}"
                    ),
                }],
            )),

            TrustEvent::SpaceTrustRevoked {
                space_id,
                granter_node_id,
                grantee_node_id,
            } => {
                let mut grants = state.grants.clone();
                grants.remove(space_id);
                Ok((
                    TrustState {
                        grants,
                        include_in_new_spaces: state.include_in_new_spaces,
                    },
                    vec![TrustEffect::RecordActivity {
                        kind: "SpaceTrustRevoked".into(),
                        detail: format!(
                            "granter={granter_node_id} grantee={grantee_node_id} space={space_id}"
                        ),
                    }],
                ))
            }

            TrustEvent::Unknown => {
                tracing::warn!("skipping unknown TrustEvent variant");
                Ok((state.clone(), vec![]))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::reducer::DomainReducer;

    fn full_caps() -> TrustCaps {
        TrustCaps {
            can_discover: true,
            can_sync_from: true,
        }
    }

    fn discover_only() -> TrustCaps {
        TrustCaps {
            can_discover: true,
            can_sync_from: false,
        }
    }

    fn grant(caps: TrustCaps) -> TrustGrant {
        TrustGrant {
            capabilities: caps,
            bundle_id: None,
        }
    }

    #[test]
    fn grant_creates_entry() {
        let state = TrustState::empty();
        let event = TrustEvent::SpaceTrustGranted {
            granter_node_id: "bob".into(),
            grantee_node_id: "carol".into(),
            space_id: "space_x".into(),
            capabilities: full_caps(),
        };

        let (new_state, effects) = TrustReducer::reduce(&state, &event).unwrap();
        assert!(new_state.can_discover("space_x"));
        assert!(new_state.can_sync_from("space_x"));
        assert_eq!(effects.len(), 1);
    }

    #[test]
    fn update_changes_capabilities() {
        let mut state = TrustState::empty();
        state.grants.insert("space_x".into(), grant(full_caps()));

        let event = TrustEvent::SpaceTrustUpdated {
            granter_node_id: "bob".into(),
            grantee_node_id: "carol".into(),
            space_id: "space_x".into(),
            capabilities: discover_only(),
        };

        let (new_state, _) = TrustReducer::reduce(&state, &event).unwrap();
        assert!(new_state.can_discover("space_x"));
        assert!(!new_state.can_sync_from("space_x"));
    }

    #[test]
    fn revoke_removes_entry() {
        let mut state = TrustState::empty();
        state.grants.insert("space_x".into(), grant(full_caps()));
        state
            .grants
            .insert("space_y".into(), grant(discover_only()));

        let event = TrustEvent::SpaceTrustRevoked {
            granter_node_id: "bob".into(),
            grantee_node_id: "carol".into(),
            space_id: "space_x".into(),
        };

        let (new_state, _) = TrustReducer::reduce(&state, &event).unwrap();
        assert!(!new_state.can_discover("space_x"));
        assert!(new_state.can_discover("space_y"));
    }

    #[test]
    fn per_space_independence() {
        let state = TrustState::empty();

        // Grant full caps for space_x
        let (state, _) = TrustReducer::reduce(
            &state,
            &TrustEvent::SpaceTrustGranted {
                granter_node_id: "bob".into(),
                grantee_node_id: "carol".into(),
                space_id: "space_x".into(),
                capabilities: full_caps(),
            },
        )
        .unwrap();

        // Grant discover-only for space_y
        let (state, _) = TrustReducer::reduce(
            &state,
            &TrustEvent::SpaceTrustGranted {
                granter_node_id: "bob".into(),
                grantee_node_id: "carol".into(),
                space_id: "space_y".into(),
                capabilities: discover_only(),
            },
        )
        .unwrap();

        // space_x: full
        assert!(state.can_discover("space_x"));
        assert!(state.can_sync_from("space_x"));

        // space_y: discover only
        assert!(state.can_discover("space_y"));
        assert!(!state.can_sync_from("space_y"));

        // space_z: nothing
        assert!(!state.can_discover("space_z"));
    }

    #[test]
    fn trust_caps_none_has_no_capabilities() {
        let caps = TrustCaps::none();
        assert!(!caps.has_any());
    }

    #[test]
    fn trust_caps_has_any_detects_single() {
        let caps = TrustCaps {
            can_discover: true,
            can_sync_from: false,
        };
        assert!(caps.has_any());
    }

    fn bundle_granted(space_id: &str, bundle_id: &str, spaces: &[&str]) -> TrustEvent {
        TrustEvent::BundleTrustGranted {
            granter_node_id: "granter".into(),
            grantee_node_id: "grantee".into(),
            space_id: space_id.into(),
            capabilities: full_caps(),
            bundle_id: bundle_id.into(),
            bundle_spaces: spaces.iter().map(|space| (*space).to_owned()).collect(),
        }
    }

    #[test]
    fn bundle_event_records_the_bundle_id_and_the_confirmed_list() {
        let spaces = ["space_x", "space_y"];
        let mut state = TrustState::empty();
        for space in spaces {
            let (next, _) =
                TrustReducer::reduce(&state, &bundle_granted(space, "bundle-1", &spaces))
                    .expect("reduce");
            state = next;
        }

        assert_eq!(
            state.grants["space_x"].bundle_id.as_deref(),
            Some("bundle-1")
        );
        assert_eq!(
            state.spaces_in_bundle("bundle-1"),
            vec!["space_x", "space_y"]
        );
        assert!(state.spaces_in_bundle("bundle-2").is_empty());
    }

    #[test]
    fn update_keeps_the_bundle_id_of_the_edge() {
        let (state, _) = TrustReducer::reduce(
            &TrustState::empty(),
            &bundle_granted("space_x", "bundle-1", &["space_x"]),
        )
        .expect("reduce");

        let (next, _) = TrustReducer::reduce(
            &state,
            &TrustEvent::SpaceTrustUpdated {
                granter_node_id: "granter".into(),
                grantee_node_id: "grantee".into(),
                space_id: "space_x".into(),
                capabilities: discover_only(),
            },
        )
        .expect("reduce");

        assert!(!next.can_sync_from("space_x"));
        assert_eq!(
            next.grants["space_x"].bundle_id.as_deref(),
            Some("bundle-1"),
            "a capability change does not detach the edge from its bundle"
        );
    }

    #[test]
    fn bundle_event_for_the_wildcard_is_ignored() {
        let (state, effects) = TrustReducer::reduce(
            &TrustState::empty(),
            &bundle_granted("*", "bundle-1", &["*"]),
        )
        .expect("reduce");
        assert!(state.grants.is_empty());
        assert!(effects.is_empty());
    }

    #[test]
    fn new_space_default_sets_the_flag_and_survives_a_revoke() {
        let (state, _) = TrustReducer::reduce(
            &TrustState::empty(),
            &TrustEvent::NewSpaceDefaultSet {
                granter_node_id: "granter".into(),
                grantee_node_id: "grantee".into(),
                include_in_new_spaces: true,
            },
        )
        .expect("reduce");
        assert!(state.include_in_new_spaces);

        let (state, _) =
            TrustReducer::reduce(&state, &bundle_granted("space_x", "bundle-1", &["space_x"]))
                .expect("reduce");
        let (state, _) = TrustReducer::reduce(
            &state,
            &TrustEvent::SpaceTrustRevoked {
                granter_node_id: "granter".into(),
                grantee_node_id: "grantee".into(),
                space_id: "space_x".into(),
            },
        )
        .expect("reduce");

        assert!(state.grants.is_empty());
        assert!(
            state.include_in_new_spaces,
            "revoking the last edge does not clear the creation-time default"
        );
    }
}
