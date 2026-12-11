use std::fmt;

use serde::{Deserialize, Serialize};

use super::reducer::{DomainReducer, ReducerResult};

// ── Peer Access State ────────────────────────────────────────────────────────

/// Represents the access state of a peer across all shares.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeerAccessState {
    /// Number of active grants for this peer.
    pub active_grants: u64,
    /// Whether the peer is on the QUIC whitelist.
    pub whitelisted: bool,
    /// The name this node gives the device. Local display state: it is never
    /// sent to the peer and never leaves this node's event log. Rows written
    /// before the field existed decode as `None`.
    #[serde(default)]
    pub label: Option<String>,
}

impl PeerAccessState {
    pub fn empty() -> Self {
        Self {
            active_grants: 0,
            whitelisted: false,
            label: None,
        }
    }
}

// ── Peer Access Events ───────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum PeerEvent {
    /// A grant was created or upserted for a peer+share.
    GrantCreated {
        node_id: String,
        share_id: String,
        capability: String,
        entitlement_id: Option<String>,
        /// The grant's stable id; empty for a grant created before the record
        /// existed, which no rung-3b path issues a window for.
        #[serde(default)]
        grant_id: String,
        /// The grant's current epoch. Every edit bumps it; rung 3b never does.
        #[serde(default)]
        epoch: u64,
    },
    /// A specific grant was revoked.
    GrantRevoked { node_id: String, share_id: String },
    /// All grants for a peer were revoked.
    AllGrantsRevoked { node_id: String },
    /// Peer was added to the QUIC whitelist.
    Whitelisted { node_id: String },
    /// Peer was removed from the QUIC whitelist.
    WhitelistRevoked { node_id: String },
    /// The local display label for the peer was set, or cleared by `None`.
    Labelled { label: Option<String> },
    /// Unknown event from a newer protocol version.
    #[serde(other)]
    Unknown,
}

// ── Peer Access Effects ──────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PeerEffect {
    /// Stop sync for a specific share.
    StopSync { share_id: String },
    /// Remove peer from QUIC whitelist (no remaining grants).
    RemoveFromWhitelist { node_id: String },
    /// Record an activity event.
    RecordActivity { kind: String, detail: String },
}

// ── Peer Reducer Error ───────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeerReducerError {
    pub message: String,
}

impl fmt::Display for PeerReducerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "peer reducer error: {}", self.message)
    }
}

impl std::error::Error for PeerReducerError {}

// ── Reducer Implementation ───────────────────────────────────────────────────

pub struct PeerAccessReducer;

impl DomainReducer for PeerAccessReducer {
    type State = PeerAccessState;
    type Event = PeerEvent;
    type Effect = PeerEffect;
    type Error = PeerReducerError;

    fn reduce(
        state: &PeerAccessState,
        event: &PeerEvent,
    ) -> ReducerResult<PeerAccessState, PeerEffect, PeerReducerError> {
        match event {
            PeerEvent::GrantCreated { .. } => Ok((
                PeerAccessState {
                    active_grants: state.active_grants + 1,
                    whitelisted: true, // grants imply whitelist
                    label: state.label.clone(),
                },
                vec![],
            )),

            PeerEvent::GrantRevoked { share_id, .. } => {
                let new_count = state.active_grants.saturating_sub(1);
                let mut effects = vec![PeerEffect::StopSync {
                    share_id: share_id.clone(),
                }];

                if new_count == 0 {
                    effects.push(PeerEffect::RemoveFromWhitelist {
                        node_id: String::new(), // filled by caller
                    });
                }

                Ok((
                    PeerAccessState {
                        active_grants: new_count,
                        whitelisted: new_count > 0,
                        label: state.label.clone(),
                    },
                    effects,
                ))
            }

            PeerEvent::AllGrantsRevoked { node_id } => Ok((
                PeerAccessState {
                    active_grants: 0,
                    whitelisted: false,
                    // The label outlives the grants: re-granting the same
                    // device restores the name without re-entering it.
                    label: state.label.clone(),
                },
                vec![
                    PeerEffect::RemoveFromWhitelist {
                        node_id: node_id.clone(),
                    },
                    PeerEffect::RecordActivity {
                        kind: "PeerRevoked".into(),
                        detail: format!("node_id={node_id}"),
                    },
                ],
            )),

            PeerEvent::Whitelisted { .. } => Ok((
                PeerAccessState {
                    whitelisted: true,
                    ..state.clone()
                },
                vec![],
            )),

            PeerEvent::WhitelistRevoked { .. } => Ok((
                PeerAccessState {
                    whitelisted: false,
                    ..state.clone()
                },
                vec![],
            )),

            PeerEvent::Labelled { label } => Ok((
                PeerAccessState {
                    label: label.clone(),
                    ..state.clone()
                },
                vec![],
            )),

            PeerEvent::Unknown => {
                tracing::warn!("skipping unknown PeerEvent variant");
                Ok((state.clone(), vec![]))
            }
        }
    }
}
