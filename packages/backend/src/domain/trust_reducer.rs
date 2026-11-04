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
/// Each field is independent — a peer can be discoverable without being
/// syncable, or syncable without receiving announcements.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct TrustCaps {
    /// Grantee can learn about granter's existence on this space.
    pub can_discover: bool,
    /// Grantee can download content from granter for this space.
    pub can_sync_from: bool,
    /// Granter will announce new content availability to grantee for this space.
    pub can_announce_to: bool,
}

impl TrustCaps {
    /// No capabilities granted.
    pub fn none() -> Self {
        Self {
            can_discover: false,
            can_sync_from: false,
            can_announce_to: false,
        }
    }

    /// Whether any capability is granted.
    pub fn has_any(&self) -> bool {
        self.can_discover || self.can_sync_from || self.can_announce_to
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

/// Sentinel space_id for wildcard trust grants that apply to all spaces.
pub const WILDCARD_SPACE: &str = "*";

impl TrustState {
    pub fn empty() -> Self {
        Self {
            grants: HashMap::new(),
        }
    }

    /// Resolve effective capabilities for a specific space.
    ///
    /// Returns the union of the space-specific grant (if any) and the wildcard
    /// grant (if any). See specs/authorization.md § "Wildcard Trust".
    ///
    /// Announcement targeting is the exception: it resolves per space through
    /// [`Self::can_announce_to_space`], because an announcement names one Space
    /// and a wildcard grant is not membership in it.
    pub fn effective_caps(&self, space_id: &str) -> TrustCaps {
        let specific = self.grants.get(space_id);
        let wildcard = self.grants.get(WILDCARD_SPACE);
        match (specific, wildcard) {
            (Some(s), Some(w)) => TrustCaps {
                can_discover: s.can_discover || w.can_discover,
                can_sync_from: s.can_sync_from || w.can_sync_from,
                can_announce_to: s.can_announce_to || w.can_announce_to,
            },
            (Some(s), None) => s.clone(),
            (None, Some(w)) => w.clone(),
            (None, None) => TrustCaps::none(),
        }
    }

    /// Check if the grantee can discover the granter on a specific space.
    pub fn can_discover(&self, space_id: &str) -> bool {
        self.effective_caps(space_id).can_discover
    }

    /// Check if the grantee can sync from the granter on a specific space.
    pub fn can_sync_from(&self, space_id: &str) -> bool {
        self.effective_caps(space_id).can_sync_from
    }

    /// Whether this state carries an effective grant for exactly `space_id`.
    ///
    /// The wildcard grant does not count: it expresses trust in a peer, not
    /// membership in any particular Space.
    pub fn has_space_grant(&self, space_id: &str) -> bool {
        self.grants.get(space_id).is_some_and(TrustCaps::has_any)
    }

    /// Whether the granter will announce to the grantee for exactly `space_id`.
    ///
    /// The wildcard grant is deliberately ignored: an announcement names one
    /// Space, so the target must be entitled in that Space itself. A wildcard
    /// `can_announce_to` alone never admits a peer to a Space's announcements.
    pub fn can_announce_to_space(&self, space_id: &str) -> bool {
        self.grants
            .get(space_id)
            .is_some_and(|caps| caps.can_announce_to)
    }

    /// Whether this peer has any trust relationship (specific or wildcard).
    pub fn has_any_trust(&self) -> bool {
        self.grants.values().any(|caps| caps.has_any())
    }

    /// Whether this peer has a wildcard trust grant.
    pub fn has_wildcard_trust(&self) -> bool {
        self.grants
            .get(WILDCARD_SPACE)
            .is_some_and(|caps| caps.has_any())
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
            can_announce_to: true,
        }
    }

    fn discover_only() -> TrustCaps {
        TrustCaps {
            can_discover: true,
            can_sync_from: false,
            can_announce_to: false,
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
        assert!(new_state.can_announce_to_space("space_x"));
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
        assert!(!new_state.can_announce_to_space("space_x"));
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
        assert!(state.can_announce_to_space("space_x"));

        // space_y: discover only
        assert!(state.can_discover("space_y"));
        assert!(!state.can_sync_from("space_y"));
        assert!(!state.can_announce_to_space("space_y"));

        // space_z: nothing
        assert!(!state.can_discover("space_z"));
    }

    #[test]
    fn wildcard_announce_does_not_reach_a_space() {
        let mut state = TrustState::empty();
        state.grants.insert(WILDCARD_SPACE.into(), full_caps());

        // Wildcard trust still resolves for discovery and sync, but it is not
        // membership in any Space, so it never widens announcements.
        assert!(state.can_discover("space_x"));
        assert!(state.can_sync_from("space_x"));
        assert!(!state.can_announce_to_space("space_x"));
        assert!(!state.has_space_grant("space_x"));
    }

    #[test]
    fn space_announce_requires_a_space_grant() {
        let mut state = TrustState::empty();
        state.grants.insert("space_x".into(), full_caps());
        state.grants.insert(WILDCARD_SPACE.into(), discover_only());

        assert!(state.can_announce_to_space("space_x"));
        assert!(state.has_space_grant("space_x"));
        assert!(!state.can_announce_to_space("space_y"));
        assert!(!state.has_space_grant("space_y"));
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
            can_announce_to: false,
        };
        assert!(caps.has_any());
    }
}
