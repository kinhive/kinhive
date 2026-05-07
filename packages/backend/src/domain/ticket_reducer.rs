use std::fmt;

use serde::{Deserialize, Serialize};

use crate::domain::ticket_policy::{TicketConstraints, default_constraints};

use super::reducer::{DomainReducer, ReducerResult};

// ── Ticket State ─────────────────────────────────────────────────────────────

/// Represents the lifecycle state of a ticket in the event-sourced model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TicketState {
    /// Ticket is active and can accept new claims.
    Pending {
        use_count: u64,
        max_uses: u64,
        entitlement_count: u64,
    },
    /// All entitlements consumed — no more claims accepted.
    Claimed { use_count: u64, max_uses: u64 },
    /// Ticket manually revoked by owner.
    Revoked,
    /// Ticket expired (past expiry time).
    Expired,
}

// ── Ticket Events ────────────────────────────────────────────────────────────

/// Domain events that can occur in the ticket lifecycle.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum TicketEvent {
    /// A new ticket was issued for a share.
    Issued {
        ticket_id: String,
        share_id: String,
        mode: String,
        #[serde(default)]
        ticket: String,
        #[serde(default)]
        created_at: String,
        #[serde(default)]
        expires_at: Option<String>,
        #[serde(default = "default_constraints")]
        constraints: TicketConstraints,
        #[serde(default)]
        cedar_policy: Option<String>,
        entitlement_count: u64,
        max_uses_per_entitlement: u64,
    },
    /// An entitlement was created for this ticket.
    EntitlementCreated {
        entitlement_id: String,
        max_uses: u64,
    },
    /// A consumer peer claimed an entitlement.
    EntitlementClaimed {
        entitlement_id: String,
        claimer_node_id: String,
    },
    /// A specific entitlement was manually revoked.
    EntitlementRevoked { entitlement_id: String },
    /// A consumer peer bound to the ticket.
    ConsumerBound { consumer_peer_id: String },
    /// Ticket constraints were updated.
    ConstraintsUpdated { new_max_uses: Option<u64> },
    /// Ticket was manually revoked.
    Revoked,
    /// Ticket expired due to time.
    Expired,
    /// Ticket re-activated with additional entitlements (future: ticket re-sharing).
    ReIssued { additional_entitlements: u64 },
}

// ── Ticket Effects ───────────────────────────────────────────────────────────

/// Side-effect descriptors produced by the ticket reducer.
/// These are NOT executed inside the reducer — they are passed to an executor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TicketEffect {
    /// Cascade revoke all pending entitlements for this ticket.
    CascadeRevokeEntitlements { ticket_id: String },
    /// Record an activity event.
    RecordActivity { kind: String, detail: String },
    /// Generate/update Cedar policy for the ticket.
    UpdateCedarPolicy { ticket_id: String },
}

// ── Ticket Reducer Error ─────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TicketReducerError {
    /// Attempted a transition from a terminal state.
    TerminalState { state: String },
    /// The event is not valid for the current state.
    InvalidTransition { state: String, event: String },
}

impl fmt::Display for TicketReducerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TerminalState { state } => {
                write!(f, "ticket is in terminal state: {state}")
            }
            Self::InvalidTransition { state, event } => {
                write!(f, "invalid transition: {event} in state {state}")
            }
        }
    }
}

impl std::error::Error for TicketReducerError {}

// ── Reducer Implementation ───────────────────────────────────────────────────

pub struct TicketReducer;

impl DomainReducer for TicketReducer {
    type State = TicketState;
    type Event = TicketEvent;
    type Effect = TicketEffect;
    type Error = TicketReducerError;

    fn reduce(
        state: &TicketState,
        event: &TicketEvent,
    ) -> ReducerResult<TicketState, TicketEffect, TicketReducerError> {
        match (state, event) {
            // ── Pending transitions ──────────────────────────────────────
            (
                TicketState::Pending {
                    use_count,
                    max_uses,
                    entitlement_count,
                },
                TicketEvent::ConsumerBound { .. },
            ) => {
                let new_count = use_count + 1;
                if new_count >= *max_uses {
                    Ok((
                        TicketState::Claimed {
                            use_count: new_count,
                            max_uses: *max_uses,
                        },
                        vec![TicketEffect::RecordActivity {
                            kind: "TicketClaimed".into(),
                            detail: format!("use_count={new_count}, max_uses={max_uses}"),
                        }],
                    ))
                } else {
                    Ok((
                        TicketState::Pending {
                            use_count: new_count,
                            max_uses: *max_uses,
                            entitlement_count: *entitlement_count,
                        },
                        vec![],
                    ))
                }
            }

            (
                TicketState::Pending {
                    entitlement_count, ..
                },
                TicketEvent::EntitlementCreated { .. },
            ) => Ok((
                TicketState::Pending {
                    use_count: state.use_count(),
                    max_uses: state.max_uses(),
                    entitlement_count: entitlement_count + 1,
                },
                vec![],
            )),

            (TicketState::Pending { .. }, TicketEvent::EntitlementRevoked { .. }) => {
                Ok((state.clone(), vec![]))
            }

            (TicketState::Pending { .. }, TicketEvent::Revoked) => {
                let ticket_id = String::new(); // filled by caller
                Ok((
                    TicketState::Revoked,
                    vec![
                        TicketEffect::CascadeRevokeEntitlements { ticket_id },
                        TicketEffect::UpdateCedarPolicy {
                            ticket_id: String::new(),
                        },
                        TicketEffect::RecordActivity {
                            kind: "TicketRevoked".into(),
                            detail: String::new(),
                        },
                    ],
                ))
            }

            (TicketState::Pending { .. }, TicketEvent::Expired) => Ok((
                TicketState::Expired,
                vec![TicketEffect::RecordActivity {
                    kind: "TicketExpired".into(),
                    detail: String::new(),
                }],
            )),

            (
                TicketState::Pending {
                    use_count,
                    max_uses,
                    entitlement_count,
                },
                TicketEvent::ConstraintsUpdated { new_max_uses },
            ) => {
                let updated_max = new_max_uses.unwrap_or(*max_uses);
                Ok((
                    TicketState::Pending {
                        use_count: *use_count,
                        max_uses: updated_max,
                        entitlement_count: *entitlement_count,
                    },
                    vec![TicketEffect::UpdateCedarPolicy {
                        ticket_id: String::new(),
                    }],
                ))
            }

            (TicketState::Pending { .. }, TicketEvent::EntitlementClaimed { .. }) => {
                // Entitlement claim doesn't change ticket state directly;
                // the ConsumerBound event handles the use_count transition.
                Ok((state.clone(), vec![]))
            }

            (TicketState::Claimed { .. }, TicketEvent::EntitlementRevoked { .. }) => {
                Ok((state.clone(), vec![]))
            }

            (TicketState::Claimed { .. }, TicketEvent::EntitlementClaimed { .. }) => {
                Ok((state.clone(), vec![]))
            }

            (TicketState::Pending { .. }, TicketEvent::Issued { .. }) => {
                // Idempotent: ticket already issued
                Ok((state.clone(), vec![]))
            }

            (
                TicketState::Pending {
                    use_count,
                    max_uses,
                    entitlement_count,
                },
                TicketEvent::ReIssued {
                    additional_entitlements,
                },
            ) => Ok((
                TicketState::Pending {
                    use_count: *use_count,
                    max_uses: *max_uses,
                    entitlement_count: entitlement_count + additional_entitlements,
                },
                vec![TicketEffect::RecordActivity {
                    kind: "TicketReIssued".into(),
                    detail: format!("additional_entitlements={additional_entitlements}"),
                }],
            )),

            // ── Claimed transitions ──────────────────────────────────────
            (
                TicketState::Claimed {
                    use_count,
                    max_uses,
                },
                TicketEvent::ReIssued {
                    additional_entitlements,
                },
            ) => Ok((
                TicketState::Pending {
                    use_count: *use_count,
                    max_uses: *max_uses,
                    entitlement_count: *additional_entitlements,
                },
                vec![TicketEffect::RecordActivity {
                    kind: "TicketReIssued".into(),
                    detail: format!("additional_entitlements={additional_entitlements}"),
                }],
            )),

            // ── Expired transitions ──────────────────────────────────────
            (TicketState::Expired, TicketEvent::ReIssued { .. }) => {
                // Future: re-issuance from expired state
                Ok((
                    TicketState::Pending {
                        use_count: 0,
                        max_uses: 1,
                        entitlement_count: 0,
                    },
                    vec![TicketEffect::RecordActivity {
                        kind: "TicketReIssued".into(),
                        detail: "from expired state".into(),
                    }],
                ))
            }

            (TicketState::Revoked, TicketEvent::EntitlementRevoked { .. }) => {
                Ok((state.clone(), vec![]))
            }

            (TicketState::Expired, TicketEvent::EntitlementRevoked { .. }) => {
                Ok((state.clone(), vec![]))
            }

            // ── Terminal states reject everything else ────────────────────
            (TicketState::Revoked, _) => Err(TicketReducerError::TerminalState {
                state: "Revoked".into(),
            }),

            (TicketState::Expired, event) => Err(TicketReducerError::InvalidTransition {
                state: "Expired".into(),
                event: format!("{event:?}"),
            }),

            (TicketState::Claimed { .. }, event) => Err(TicketReducerError::InvalidTransition {
                state: "Claimed".into(),
                event: format!("{event:?}"),
            }),
        }
    }
}

// ── State helpers ────────────────────────────────────────────────────────────

impl TicketState {
    pub fn use_count(&self) -> u64 {
        match self {
            Self::Pending { use_count, .. } | Self::Claimed { use_count, .. } => *use_count,
            Self::Revoked | Self::Expired => 0,
        }
    }

    pub fn max_uses(&self) -> u64 {
        match self {
            Self::Pending { max_uses, .. } | Self::Claimed { max_uses, .. } => *max_uses,
            Self::Revoked | Self::Expired => 0,
        }
    }

    pub fn is_terminal(&self) -> bool {
        matches!(self, Self::Revoked | Self::Expired)
    }
}
