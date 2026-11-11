use std::fmt;

use serde::{Deserialize, Serialize};

use crate::domain::ticket_policy::{TicketConstraint, TicketConstraints};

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
    /// Unknown variant from a newer protocol version.
    #[serde(other)]
    Unknown,
}

// ── Ticket Window ────────────────────────────────────────────────────────────

/// The usage window in force for a ticket: when the window opens, when it
/// closes and which constraints apply. Carried on `ReIssued` so a projection
/// rebuild can reset the ticket window from the event log alone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TicketWindow {
    pub created_at: String,
    pub expires_at: Option<String>,
    pub constraints: TicketConstraints,
}

// ── Ticket Events ────────────────────────────────────────────────────────────

/// Domain events that can occur in the ticket lifecycle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TicketEvent {
    /// A new ticket was issued for a share.
    Issued {
        ticket_id: String,
        share_id: String,
        mode: String,
        ticket: String,
        created_at: String,
        expires_at: Option<String>,
        /// Deadline for redeeming the invite carried by this ticket; absent in
        /// events written before invites had a lifetime of their own.
        #[serde(default)]
        link_expires_at: Option<String>,
        constraints: TicketConstraints,
        cedar_policy: Option<String>,
        entitlement_count: u64,
        max_uses_per_entitlement: u64,
    },
    /// An entitlement was created for this ticket.
    EntitlementCreated {
        entitlement_id: String,
        max_uses: u64,
        /// Deadline for redeeming this entitlement's invite. Absent in events
        /// written before invites had a lifetime of their own.
        #[serde(default)]
        link_expires_at: Option<String>,
    },
    /// A consumer peer claimed an entitlement.
    EntitlementClaimed {
        entitlement_id: String,
        claimer_node_id: String,
    },
    /// A specific entitlement was manually revoked.
    EntitlementRevoked { entitlement_id: String },
    /// An entitlement's expiry was swept: its grants were cascade-revoked.
    EntitlementExpired { entitlement_id: String },
    /// A consumer peer bound to the ticket.
    ConsumerBound { consumer_peer_id: String },
    /// Ticket constraints were updated. `constraints` is the full replacement
    /// set; events written before full-set updates carry only `new_max_uses`
    /// and apply as a max-uses-only change.
    ConstraintsUpdated {
        new_max_uses: Option<u64>,
        #[serde(default)]
        constraints: Option<TicketConstraints>,
    },
    /// Ticket was manually revoked.
    Revoked,
    /// Ticket expired due to time.
    Expired,
    /// Ticket re-activated with additional entitlements and a fresh usage
    /// window. `window` is absent in events written before Story 87, which
    /// keep the original ticket window on replay.
    ReIssued {
        additional_entitlements: u64,
        #[serde(default)]
        window: Option<TicketWindow>,
    },
    /// Unknown event from a newer protocol version.
    #[serde(other)]
    Unknown,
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

            (TicketState::Pending { .. }, TicketEvent::EntitlementExpired { .. }) => {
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
                TicketEvent::ConstraintsUpdated {
                    new_max_uses,
                    constraints,
                },
            ) => {
                let updated_max = match constraints {
                    Some(set) => set
                        .iter()
                        .find_map(|c| match c {
                            TicketConstraint::MaxUses { max } => Some(*max),
                            #[allow(unreachable_patterns)]
                            _ => None,
                        })
                        .unwrap_or(1),
                    None => new_max_uses.unwrap_or(*max_uses),
                };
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

            (TicketState::Claimed { .. }, TicketEvent::EntitlementExpired { .. }) => {
                Ok((state.clone(), vec![]))
            }

            (TicketState::Claimed { .. }, TicketEvent::EntitlementClaimed { .. }) => {
                Ok((state.clone(), vec![]))
            }

            (TicketState::Claimed { .. }, TicketEvent::Revoked) => Ok((
                TicketState::Revoked,
                vec![
                    TicketEffect::CascadeRevokeEntitlements {
                        ticket_id: String::new(),
                    },
                    TicketEffect::UpdateCedarPolicy {
                        ticket_id: String::new(),
                    },
                    TicketEffect::RecordActivity {
                        kind: "TicketRevoked".into(),
                        detail: "revoked from claimed state".into(),
                    },
                ],
            )),

            (TicketState::Claimed { .. }, TicketEvent::ConsumerBound { .. }) => {
                // Already claimed — additional consumer bindings are no-ops for state.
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
                    window,
                },
            ) => Ok((
                TicketState::Pending {
                    use_count: *use_count,
                    max_uses: reissued_max_uses(window.as_ref(), *max_uses),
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
                    ..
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
            (
                TicketState::Expired,
                TicketEvent::ReIssued {
                    additional_entitlements,
                    ..
                },
            ) => Ok((
                TicketState::Pending {
                    use_count: 0,
                    max_uses: 1,
                    entitlement_count: *additional_entitlements,
                },
                vec![TicketEffect::RecordActivity {
                    kind: "TicketReIssued".into(),
                    detail: format!(
                        "from expired state, additional_entitlements={additional_entitlements}"
                    ),
                }],
            )),

            (TicketState::Revoked, TicketEvent::EntitlementRevoked { .. }) => {
                Ok((state.clone(), vec![]))
            }

            (TicketState::Expired, TicketEvent::EntitlementRevoked { .. }) => {
                Ok((state.clone(), vec![]))
            }

            (TicketState::Revoked, TicketEvent::EntitlementExpired { .. }) => {
                Ok((state.clone(), vec![]))
            }

            (TicketState::Expired, TicketEvent::EntitlementExpired { .. }) => {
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

            // ── Unknown variants (forward-compat) ────────────────────────
            (_, TicketEvent::Unknown) => {
                tracing::warn!("skipping unknown TicketEvent variant");
                Ok((state.clone(), vec![]))
            }
            (TicketState::Unknown, _) => {
                tracing::warn!("reducer invoked on Unknown TicketState, no-op");
                Ok((state.clone(), vec![]))
            }
        }
    }
}

// ── State helpers ────────────────────────────────────────────────────────────

/// Claim cap in force after a re-issue: the cap carried by the new window,
/// or the cap already in force when the event has no window to apply.
fn reissued_max_uses(window: Option<&TicketWindow>, current: u64) -> u64 {
    window
        .and_then(|window| crate::domain::ticket_policy::max_uses_of(&window.constraints))
        .unwrap_or(current)
}

impl TicketState {
    pub fn use_count(&self) -> u64 {
        match self {
            Self::Pending { use_count, .. } | Self::Claimed { use_count, .. } => *use_count,
            Self::Revoked | Self::Expired | Self::Unknown => 0,
        }
    }

    pub fn max_uses(&self) -> u64 {
        match self {
            Self::Pending { max_uses, .. } | Self::Claimed { max_uses, .. } => *max_uses,
            Self::Revoked | Self::Expired | Self::Unknown => 0,
        }
    }

    pub fn is_terminal(&self) -> bool {
        matches!(self, Self::Revoked | Self::Expired)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::reducer::DomainReducer;

    /// Spec: specs/ticket-lifecycle.md § "Cross-Version Enum Compatibility"
    #[test]
    fn unknown_event_deserializes_from_future_variant() {
        // Simulate a JSON payload from a newer version with an unknown event type.
        let json = r#""FutureEventVariantThatDoesNotExist""#;
        let event: TicketEvent = serde_json::from_str(json).unwrap();
        assert_eq!(event, TicketEvent::Unknown);
    }

    /// Spec: specs/ticket-lifecycle.md § "Cross-Version Enum Compatibility"
    #[test]
    fn unknown_state_deserializes_from_future_variant() {
        let json = r#""SomeNewState""#;
        let state: TicketState = serde_json::from_str(json).unwrap();
        assert_eq!(state, TicketState::Unknown);
    }

    /// Spec: specs/ticket-lifecycle.md § "Re-Issue State Transitions"
    #[test]
    fn reissued_event_without_window_deserializes_from_old_payload() {
        let json = r#"{"ReIssued":{"additional_entitlements":5}}"#;
        let event: TicketEvent = serde_json::from_str(json).unwrap();
        assert_eq!(
            event,
            TicketEvent::ReIssued {
                additional_entitlements: 5,
                window: None,
            }
        );
    }

    /// Spec: specs/ticket-lifecycle.md § "Invite Link Lifetime"
    #[test]
    fn issued_event_without_link_deadline_deserializes_from_old_payload() {
        let json = r#"{"Issued":{"ticket_id":"t","share_id":"s","mode":"Read","ticket":"ticket","created_at":"2026-01-01T00:00:00Z","expires_at":null,"constraints":[],"cedar_policy":null,"entitlement_count":1,"max_uses_per_entitlement":1}}"#;
        let event: TicketEvent = serde_json::from_str(json).unwrap();
        match event {
            TicketEvent::Issued {
                link_expires_at, ..
            } => assert_eq!(link_expires_at, None),
            other => panic!("unexpected event: {other:?}"),
        }
    }

    /// Spec: specs/ticket-lifecycle.md § "Invite Link Lifetime"
    #[test]
    fn entitlement_created_without_link_deadline_deserializes_from_old_payload() {
        let json = r#"{"EntitlementCreated":{"entitlement_id":"e","max_uses":1}}"#;
        let event: TicketEvent = serde_json::from_str(json).unwrap();
        match event {
            TicketEvent::EntitlementCreated {
                link_expires_at, ..
            } => assert_eq!(link_expires_at, None),
            other => panic!("unexpected event: {other:?}"),
        }
    }

    /// Spec: specs/ticket-lifecycle.md § "Invite Link Lifetime"
    #[test]
    fn issued_event_round_trips_the_link_deadline() {
        let event: TicketEvent = serde_json::from_str(
            r#"{"Issued":{"ticket_id":"t","share_id":"s","mode":"Read","ticket":"ticket","created_at":"2026-01-01T00:00:00Z","expires_at":null,"link_expires_at":"2026-01-02T00:00:00+00:00","constraints":[],"cedar_policy":null,"entitlement_count":1,"max_uses_per_entitlement":1}}"#,
        )
        .unwrap();
        let encoded = serde_json::to_string(&event).unwrap();
        let decoded: TicketEvent = serde_json::from_str(&encoded).unwrap();
        match decoded {
            TicketEvent::Issued {
                link_expires_at, ..
            } => assert_eq!(
                link_expires_at.as_deref(),
                Some("2026-01-02T00:00:00+00:00")
            ),
            other => panic!("unexpected event: {other:?}"),
        }
    }

    /// Spec: specs/ticket-lifecycle.md § "Cross-Version Enum Compatibility"
    #[test]
    fn reducer_skips_unknown_event_without_error() {
        let state = TicketState::Pending {
            use_count: 0,
            max_uses: 1,
            entitlement_count: 1,
        };
        let result = TicketReducer::reduce(&state, &TicketEvent::Unknown);
        assert!(result.is_ok());
        let (new_state, effects) = result.unwrap();
        assert_eq!(new_state, state); // state unchanged
        assert!(effects.is_empty());
    }

    /// Spec: specs/ticket-lifecycle.md § "Cross-Version Enum Compatibility"
    #[test]
    fn reducer_no_ops_on_unknown_state() {
        let state = TicketState::Unknown;
        let event = TicketEvent::Revoked;
        let result = TicketReducer::reduce(&state, &event);
        assert!(result.is_ok());
        let (new_state, _) = result.unwrap();
        assert_eq!(new_state, TicketState::Unknown);
    }
}
