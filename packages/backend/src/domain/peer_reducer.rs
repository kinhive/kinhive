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
    /// Whether the peer is trusted (persisted).
    pub trusted: bool,
}

impl PeerAccessState {
    pub fn empty() -> Self {
        Self {
            active_grants: 0,
            whitelisted: false,
            trusted: false,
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
    },
    /// A specific grant was revoked.
    GrantRevoked { node_id: String, share_id: String },
    /// All grants for a peer were revoked.
    AllGrantsRevoked { node_id: String },
    /// Peer was added to the QUIC whitelist.
    Whitelisted { node_id: String },
    /// Peer was removed from the QUIC whitelist.
    WhitelistRevoked { node_id: String },
    /// Peer was added to the trusted set.
    TrustAdded { node_id: String },
    /// Peer was removed from the trusted set.
    TrustRemoved { node_id: String },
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
                    trusted: state.trusted,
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
                        trusted: state.trusted,
                    },
                    effects,
                ))
            }

            PeerEvent::AllGrantsRevoked { node_id } => Ok((
                PeerAccessState {
                    active_grants: 0,
                    whitelisted: false,
                    trusted: false,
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

            PeerEvent::TrustAdded { .. } => Ok((
                PeerAccessState {
                    trusted: true,
                    ..state.clone()
                },
                vec![],
            )),

            PeerEvent::TrustRemoved { .. } => Ok((
                PeerAccessState {
                    trusted: false,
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
