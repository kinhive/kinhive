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
    pub granter_node_id: String,
    pub grantee_node_id: String,
    pub space_id: String,
    pub capabilities: TrustCaps,
}

// ── Trust State ──────────────────────────────────────────────────────────────

/// Materialized trust state for a specific (granter, grantee) pair.
///
/// Stream key: `trust:{granter_node_id}:{grantee_node_id}`
///
/// Tracks per-space capabilities that the granter has issued to the grantee.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrustState {
    /// Per-space capabilities: space_id → TrustCaps
    pub grants: HashMap<String, TrustCaps>,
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
            .cloned()
            .unwrap_or_else(TrustCaps::none)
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
        self.grants.values().any(|caps| caps.has_any())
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
                ..
            } => {
                let mut grants = state.grants.clone();
                grants.insert(space_id.clone(), capabilities.clone());
                Ok((
                    TrustState { grants },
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
                ..
            } => {
                let mut grants = state.grants.clone();
                grants.insert(space_id.clone(), capabilities.clone());
                Ok((
                    TrustState { grants },
                    vec![TrustEffect::RecordActivity {
                        kind: "SpaceTrustUpdated".into(),
                        detail: format!(
                            "granter={granter_node_id} grantee={grantee_node_id} space={space_id}"
                        ),
                    }],
                ))
            }

            TrustEvent::SpaceTrustRevoked {
                space_id,
                granter_node_id,
                grantee_node_id,
            } => {
                let mut grants = state.grants.clone();
                grants.remove(space_id);
                Ok((
                    TrustState { grants },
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
        state.grants.insert("space_x".into(), full_caps());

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
        state.grants.insert("space_x".into(), full_caps());
        state.grants.insert("space_y".into(), discover_only());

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
}
