//! Unit tests for the three domain reducers: ticket, peer, and sync.
//!
//! All reducers are pure functions — no IO, no database, no runtime.
//! Tests verify state transitions, effect descriptors, and error cases.

use kinhive_backend::domain::reducer::{DomainReducer, reduce_batch};

// ═══════════════════════════════════════════════════════════════════════════
// Ticket Reducer Tests
// ═══════════════════════════════════════════════════════════════════════════

mod ticket_reducer_tests {
    use super::*;
    use kinhive_backend::ticket_policy::{TicketConstraint, TicketConstraints};
    use kinhive_backend::ticket_reducer::{
        TicketEffect, TicketEvent, TicketReducer, TicketReducerError, TicketState, TicketWindow,
    };

    fn reissue_window(constraints: TicketConstraints) -> TicketWindow {
        TicketWindow {
            created_at: "2026-01-01T00:00:00Z".into(),
            expires_at: None,
            constraints,
        }
    }

    fn pending(use_count: u64, max_uses: u64, entitlement_count: u64) -> TicketState {
        TicketState::Pending {
            use_count,
            max_uses,
            entitlement_count,
        }
    }

    /// Spec: specs/ticket-lifecycle.md § "Ticket State Machine"
    #[test]
    fn issued_event_is_idempotent_on_pending() {
        let state = pending(0, 3, 0);
        let event = TicketEvent::Issued {
            ticket_id: "t1".into(),
            share_id: "s1".into(),
            mode: "Write".into(),
            ticket: "ticket-string".into(),
            created_at: "2026-01-01T00:00:00Z".into(),
            expires_at: None,
            constraints: vec![],
            cedar_policy: None,
            entitlement_count: 2,
            max_uses_per_entitlement: 1,
            link_expires_at: None,
        };
        let (new_state, effects) = TicketReducer::reduce(&state, &event).unwrap();
        assert_eq!(new_state, state);
        assert!(effects.is_empty());
    }

    /// Spec: specs/ticket-lifecycle.md § "Ticket State Machine"
    #[test]
    fn entitlement_created_increments_count() {
        let state = pending(0, 3, 0);
        let event = TicketEvent::EntitlementCreated {
            entitlement_id: "e1".into(),
            max_uses: 1,
            link_expires_at: None,
        };
        let (new_state, _) = TicketReducer::reduce(&state, &event).unwrap();
        assert_eq!(new_state, pending(0, 3, 1),);
    }

    /// Spec: specs/ticket-lifecycle.md § "Ticket State Machine"
    #[test]
    fn consumer_bound_increments_use_count() {
        let state = pending(0, 3, 2);
        let event = TicketEvent::ConsumerBound {
            consumer_peer_id: "peer1".into(),
        };
        let (new_state, effects) = TicketReducer::reduce(&state, &event).unwrap();
        assert_eq!(new_state, pending(1, 3, 2));
        assert!(effects.is_empty());
    }

    /// Spec: specs/ticket-lifecycle.md § "Ticket State Machine"
    #[test]
    fn consumer_bound_transitions_to_claimed_at_max() {
        let state = pending(2, 3, 2);
        let event = TicketEvent::ConsumerBound {
            consumer_peer_id: "peer3".into(),
        };
        let (new_state, effects) = TicketReducer::reduce(&state, &event).unwrap();
        assert_eq!(
            new_state,
            TicketState::Claimed {
                use_count: 3,
                max_uses: 3,
            }
        );
        assert!(effects.iter().any(
            |e| matches!(e, TicketEffect::RecordActivity { kind, .. } if kind == "TicketClaimed")
        ));
    }

    /// Spec: specs/ticket-lifecycle.md § "Ticket State Machine"
    #[test]
    fn revoke_from_pending_produces_cascade_effect() {
        let state = pending(1, 3, 2);
        let (new_state, effects) = TicketReducer::reduce(&state, &TicketEvent::Revoked).unwrap();
        assert_eq!(new_state, TicketState::Revoked);
        assert!(
            effects
                .iter()
                .any(|e| matches!(e, TicketEffect::CascadeRevokeEntitlements { .. }))
        );
        assert!(
            effects
                .iter()
                .any(|e| matches!(e, TicketEffect::UpdateCedarPolicy { .. }))
        );
    }

    /// Spec: specs/ticket-lifecycle.md § "Ticket State Machine"
    #[test]
    fn expired_from_pending() {
        let state = pending(0, 3, 1);
        let (new_state, effects) = TicketReducer::reduce(&state, &TicketEvent::Expired).unwrap();
        assert_eq!(new_state, TicketState::Expired);
        assert!(effects.iter().any(
            |e| matches!(e, TicketEffect::RecordActivity { kind, .. } if kind == "TicketExpired")
        ));
    }

    /// Spec: specs/ticket-lifecycle.md § "Ticket State Machine"
    #[test]
    fn constraints_updated_changes_max_uses() {
        let state = pending(1, 3, 2);
        let event = TicketEvent::ConstraintsUpdated {
            new_max_uses: Some(10),
            constraints: None,
        };
        let (new_state, effects) = TicketReducer::reduce(&state, &event).unwrap();
        assert_eq!(new_state, pending(1, 10, 2));
        assert!(
            effects
                .iter()
                .any(|e| matches!(e, TicketEffect::UpdateCedarPolicy { .. }))
        );
    }

    /// Spec: specs/ticket-lifecycle.md § "Ticket State Machine"
    #[test]
    fn constraints_updated_preserves_max_uses_when_none() {
        let state = pending(1, 5, 2);
        let event = TicketEvent::ConstraintsUpdated {
            new_max_uses: None,
            constraints: None,
        };
        let (new_state, _) = TicketReducer::reduce(&state, &event).unwrap();
        assert_eq!(new_state, pending(1, 5, 2));
    }

    /// Spec: specs/ticket-lifecycle.md § "Ticket State Machine"
    #[test]
    fn re_issued_from_claimed_reactivates() {
        let state = TicketState::Claimed {
            use_count: 3,
            max_uses: 3,
        };
        let event = TicketEvent::ReIssued {
            window: None,
            additional_entitlements: 5,
        };
        let (new_state, effects) = TicketReducer::reduce(&state, &event).unwrap();
        assert_eq!(new_state, pending(3, 3, 5));
        assert!(effects.iter().any(
            |e| matches!(e, TicketEffect::RecordActivity { kind, .. } if kind == "TicketReIssued")
        ));
    }

    /// Spec: specs/ticket-lifecycle.md § "Ticket State Machine"
    #[test]
    fn re_issued_from_pending_adds_entitlements() {
        let state = pending(1, 3, 2);
        let event = TicketEvent::ReIssued {
            window: None,
            additional_entitlements: 3,
        };
        let (new_state, _) = TicketReducer::reduce(&state, &event).unwrap();
        assert_eq!(new_state, pending(1, 3, 5));
    }

    /// Spec: specs/ticket-lifecycle.md § "Re-Issue State Transitions"
    #[test]
    fn re_issued_from_pending_adopts_the_window_max_uses() {
        let state = pending(1, 3, 2);
        let event = TicketEvent::ReIssued {
            window: Some(reissue_window(vec![TicketConstraint::MaxUses { max: 1 }])),
            additional_entitlements: 3,
        };
        let (new_state, _) = TicketReducer::reduce(&state, &event).unwrap();
        assert_eq!(
            new_state,
            pending(1, 1, 5),
            "the re-share window's cap replaces the raised cap"
        );
    }

    /// Spec: specs/ticket-lifecycle.md § "Re-Issue State Transitions"
    #[test]
    fn re_issued_from_pending_keeps_max_uses_when_the_window_sets_none() {
        let state = pending(1, 3, 2);
        let event = TicketEvent::ReIssued {
            window: Some(reissue_window(vec![TicketConstraint::ExpiresAfter {
                duration_secs: 60,
            }])),
            additional_entitlements: 1,
        };
        let (new_state, _) = TicketReducer::reduce(&state, &event).unwrap();
        assert_eq!(new_state, pending(1, 3, 3));
    }

    /// Spec: specs/ticket-lifecycle.md § "Ticket State Machine"
    #[test]
    fn re_issued_from_expired_reactivates() {
        let state = TicketState::Expired;
        let event = TicketEvent::ReIssued {
            window: None,
            additional_entitlements: 2,
        };
        let (new_state, _) = TicketReducer::reduce(&state, &event).unwrap();
        assert_eq!(new_state, pending(0, 1, 2));
    }

    /// Spec: specs/ticket-lifecycle.md § "Ticket State Machine"
    #[test]
    fn revoked_state_rejects_all_events() {
        let state = TicketState::Revoked;
        let events = vec![
            TicketEvent::ConsumerBound {
                consumer_peer_id: "p".into(),
            },
            TicketEvent::Revoked,
            TicketEvent::Expired,
            TicketEvent::EntitlementCreated {
                entitlement_id: "e".into(),
                max_uses: 1,
                link_expires_at: None,
            },
            TicketEvent::ReIssued {
                window: None,
                additional_entitlements: 1,
            },
        ];
        for event in &events {
            let err = TicketReducer::reduce(&state, event).unwrap_err();
            assert!(matches!(err, TicketReducerError::TerminalState { .. }));
        }
    }

    /// Spec: specs/ticket-lifecycle.md § "Ticket State Machine"
    #[test]
    fn claimed_can_be_revoked() {
        let state = TicketState::Claimed {
            use_count: 3,
            max_uses: 3,
        };
        let (new_state, effects) = TicketReducer::reduce(&state, &TicketEvent::Revoked).unwrap();
        assert_eq!(new_state, TicketState::Revoked);
        assert!(
            effects
                .iter()
                .any(|e| matches!(e, TicketEffect::CascadeRevokeEntitlements { .. }))
        );
    }

    /// Spec: specs/ticket-lifecycle.md § "Ticket State Machine"
    #[test]
    fn claimed_consumer_bound_is_noop() {
        let state = TicketState::Claimed {
            use_count: 1,
            max_uses: 1,
        };
        let (new_state, effects) = TicketReducer::reduce(
            &state,
            &TicketEvent::ConsumerBound {
                consumer_peer_id: "p2".into(),
            },
        )
        .unwrap();
        assert_eq!(new_state, state);
        assert!(effects.is_empty());
    }

    /// Spec: specs/ticket-lifecycle.md § "Ticket State Machine"
    #[test]
    fn entitlement_claimed_is_noop_on_pending() {
        let state = pending(0, 3, 2);
        let event = TicketEvent::EntitlementClaimed {
            entitlement_id: "e1".into(),
            claimer_node_id: "n1".into(),
        };
        let (new_state, effects) = TicketReducer::reduce(&state, &event).unwrap();
        assert_eq!(new_state, state);
        assert!(effects.is_empty());
    }

    /// Spec: specs/ticket-lifecycle.md § "Ticket State Machine"
    #[test]
    fn remote_claim_event_sequence_transitions_correctly() {
        // Simulates the ALPN handler emitting EntitlementClaimed then ConsumerBound
        let initial = pending(0, 1, 1);

        // EntitlementClaimed is a no-op on ticket state
        let (after_claim, effects) = TicketReducer::reduce(
            &initial,
            &TicketEvent::EntitlementClaimed {
                entitlement_id: "e1".into(),
                claimer_node_id: "remote-peer".into(),
            },
        )
        .unwrap();
        assert_eq!(after_claim, initial);
        assert!(effects.is_empty());

        // ConsumerBound transitions Pending → Claimed (max_uses=1)
        let (after_bind, effects) = TicketReducer::reduce(
            &after_claim,
            &TicketEvent::ConsumerBound {
                consumer_peer_id: "remote-peer".into(),
            },
        )
        .unwrap();
        assert_eq!(
            after_bind,
            TicketState::Claimed {
                use_count: 1,
                max_uses: 1
            }
        );
        assert!(effects.iter().any(
            |e| matches!(e, TicketEffect::RecordActivity { kind, .. } if kind == "TicketClaimed")
        ));

        // Revoked from Claimed state works
        let (after_revoke, effects) =
            TicketReducer::reduce(&after_bind, &TicketEvent::Revoked).unwrap();
        assert_eq!(after_revoke, TicketState::Revoked);
        assert!(
            effects
                .iter()
                .any(|e| matches!(e, TicketEffect::CascadeRevokeEntitlements { .. }))
        );
    }

    /// Spec: specs/ticket-lifecycle.md § "Ticket State Machine"
    #[test]
    fn entitlement_revoked_is_noop_on_pending() {
        let state = pending(0, 3, 2);
        let event = TicketEvent::EntitlementRevoked {
            entitlement_id: "e1".into(),
        };
        let (new_state, effects) = TicketReducer::reduce(&state, &event).unwrap();
        assert_eq!(new_state, state);
        assert!(effects.is_empty());
    }

    /// Spec: specs/ticket-lifecycle.md § "Ticket State Machine"
    #[test]
    fn batch_issue_then_bind_then_revoke() {
        let initial = pending(0, 2, 0);
        let events = vec![
            TicketEvent::EntitlementCreated {
                entitlement_id: "e1".into(),
                max_uses: 1,
                link_expires_at: None,
            },
            TicketEvent::EntitlementCreated {
                entitlement_id: "e2".into(),
                max_uses: 1,
                link_expires_at: None,
            },
            TicketEvent::ConsumerBound {
                consumer_peer_id: "p1".into(),
            },
            TicketEvent::ConsumerBound {
                consumer_peer_id: "p2".into(),
            },
        ];
        let (final_state, _) = reduce_batch::<TicketReducer>(&initial, &events).unwrap();
        assert_eq!(
            final_state,
            TicketState::Claimed {
                use_count: 2,
                max_uses: 2,
            }
        );
    }

    #[test]
    fn state_helper_is_terminal() {
        assert!(!pending(0, 1, 0).is_terminal());
        assert!(TicketState::Revoked.is_terminal());
        assert!(TicketState::Expired.is_terminal());
        assert!(
            !TicketState::Claimed {
                use_count: 1,
                max_uses: 1
            }
            .is_terminal()
        );
    }

    /// Spec: specs/ticket-lifecycle.md § "Ticket Expiry Cleanup"
    #[test]
    fn entitlement_expired_is_noop_in_every_state() {
        let states = [
            pending(0, 1, 1),
            TicketState::Claimed {
                use_count: 1,
                max_uses: 1,
            },
            TicketState::Expired,
            TicketState::Revoked,
        ];
        for state in states {
            let event = TicketEvent::EntitlementExpired {
                entitlement_id: "e1".into(),
            };
            let (new_state, effects) = TicketReducer::reduce(&state, &event).unwrap();
            assert_eq!(new_state, state);
            assert!(effects.is_empty());
        }
    }
}

// ═══════════════════════════════════════════════════════════════════════════
// Peer Reducer Tests
// ═══════════════════════════════════════════════════════════════════════════

mod peer_reducer_tests {
    use super::*;
    use kinhive_backend::peer_reducer::{
        PeerAccessReducer, PeerAccessState, PeerEffect, PeerEvent,
    };

    fn empty() -> PeerAccessState {
        PeerAccessState::empty()
    }

    /// Spec: specs/authorization.md § "Whitelist Enforcement"
    #[test]
    fn grant_created_increments_count_and_whitelists() {
        let state = empty();
        let event = PeerEvent::GrantCreated {
            node_id: "n1".into(),
            share_id: "s1".into(),
            capability: "Read".into(),
            entitlement_id: Some("e1".into()),
            grant_id: kinhive_backend::services::window_service::new_grant_id(),
            epoch: 0,
        };
        let (new_state, effects) = PeerAccessReducer::reduce(&state, &event).unwrap();
        assert_eq!(new_state.active_grants, 1);
        assert!(new_state.whitelisted);
        assert!(effects.is_empty());
    }

    /// Spec: specs/authorization.md § "Whitelist Enforcement"
    #[test]
    fn grant_revoked_decrements_and_stops_sync() {
        let state = PeerAccessState {
            active_grants: 2,
            whitelisted: true,
            label: None,
        };
        let event = PeerEvent::GrantRevoked {
            node_id: "n1".into(),
            share_id: "s1".into(),
        };
        let (new_state, effects) = PeerAccessReducer::reduce(&state, &event).unwrap();
        assert_eq!(new_state.active_grants, 1);
        assert!(new_state.whitelisted);
        assert!(
            effects
                .iter()
                .any(|e| matches!(e, PeerEffect::StopSync { share_id } if share_id == "s1"))
        );
    }

    /// Spec: specs/authorization.md § "Whitelist Enforcement"
    #[test]
    fn grant_revoked_last_grant_removes_whitelist() {
        let state = PeerAccessState {
            active_grants: 1,
            whitelisted: true,
            label: None,
        };
        let event = PeerEvent::GrantRevoked {
            node_id: "n1".into(),
            share_id: "s1".into(),
        };
        let (new_state, effects) = PeerAccessReducer::reduce(&state, &event).unwrap();
        assert_eq!(new_state.active_grants, 0);
        assert!(!new_state.whitelisted);
        assert!(
            effects
                .iter()
                .any(|e| matches!(e, PeerEffect::RemoveFromWhitelist { .. }))
        );
    }

    /// Spec: specs/authorization.md § "Whitelist Enforcement"
    #[test]
    fn all_grants_revoked_resets_everything() {
        let state = PeerAccessState {
            active_grants: 5,
            whitelisted: true,
            label: None,
        };
        let event = PeerEvent::AllGrantsRevoked {
            node_id: "n1".into(),
        };
        let (new_state, effects) = PeerAccessReducer::reduce(&state, &event).unwrap();
        assert_eq!(
            new_state,
            PeerAccessState {
                active_grants: 0,
                whitelisted: false,
                label: None,
            }
        );
        assert!(
            effects
                .iter()
                .any(|e| matches!(e, PeerEffect::RemoveFromWhitelist { .. }))
        );
        assert!(effects.iter().any(
            |e| matches!(e, PeerEffect::RecordActivity { kind, .. } if kind == "PeerRevoked")
        ));
    }

    /// Spec: specs/authorization.md § "Peer Labels" [PEERLABEL-001]
    #[test]
    fn label_is_set_and_cleared_by_the_labelled_event() {
        let state = empty();
        let (state, effects) = PeerAccessReducer::reduce(
            &state,
            &PeerEvent::Labelled {
                label: Some("Laptop Ani".into()),
            },
        )
        .unwrap();
        assert_eq!(state.label.as_deref(), Some("Laptop Ani"));
        assert!(effects.is_empty());

        let (state, _) =
            PeerAccessReducer::reduce(&state, &PeerEvent::Labelled { label: None }).unwrap();
        assert_eq!(state.label, None);
    }

    /// Spec: specs/authorization.md § "Peer Labels" [PEERLABEL-003] [PEERLABEL-004]
    #[test]
    fn label_survives_grant_and_revocation_events() {
        let state = PeerAccessState {
            active_grants: 1,
            whitelisted: true,
            label: Some("Laptop Ani".into()),
        };
        let (granted, _) = PeerAccessReducer::reduce(
            &state,
            &PeerEvent::GrantCreated {
                node_id: "n1".into(),
                share_id: "s2".into(),
                capability: "Read".into(),
                entitlement_id: None,
                grant_id: kinhive_backend::services::window_service::new_grant_id(),
                epoch: 0,
            },
        )
        .unwrap();
        assert_eq!(granted.label.as_deref(), Some("Laptop Ani"));

        let (revoked, _) = PeerAccessReducer::reduce(
            &granted,
            &PeerEvent::AllGrantsRevoked {
                node_id: "n1".into(),
            },
        )
        .unwrap();
        assert_eq!(revoked.active_grants, 0);
        assert_eq!(revoked.label.as_deref(), Some("Laptop Ani"));
    }

    /// Spec: specs/authorization.md § "Whitelist Enforcement"
    #[test]
    fn whitelist_toggle() {
        let state = empty();
        let (state, _) = PeerAccessReducer::reduce(
            &state,
            &PeerEvent::Whitelisted {
                node_id: "n1".into(),
            },
        )
        .unwrap();
        assert!(state.whitelisted);
        let (state, _) = PeerAccessReducer::reduce(
            &state,
            &PeerEvent::WhitelistRevoked {
                node_id: "n1".into(),
            },
        )
        .unwrap();
        assert!(!state.whitelisted);
    }

    /// Spec: specs/authorization.md § "Whitelist Enforcement"
    #[test]
    fn batch_grants_then_revoke_all() {
        let initial = empty();
        let events = vec![
            PeerEvent::GrantCreated {
                node_id: "n1".into(),
                share_id: "s1".into(),
                capability: "Read".into(),
                entitlement_id: None,
                grant_id: kinhive_backend::services::window_service::new_grant_id(),
                epoch: 0,
            },
            PeerEvent::GrantCreated {
                node_id: "n1".into(),
                share_id: "s2".into(),
                capability: "Write".into(),
                entitlement_id: None,
                grant_id: kinhive_backend::services::window_service::new_grant_id(),
                epoch: 0,
            },
            PeerEvent::AllGrantsRevoked {
                node_id: "n1".into(),
            },
        ];
        let (final_state, effects) = reduce_batch::<PeerAccessReducer>(&initial, &events).unwrap();
        assert_eq!(final_state.active_grants, 0);
        assert!(!final_state.whitelisted);
        assert!(
            effects
                .iter()
                .any(|e| matches!(e, PeerEffect::RemoveFromWhitelist { .. }))
        );
    }

    #[test]
    fn saturating_revoke_from_zero() {
        let state = empty();
        let event = PeerEvent::GrantRevoked {
            node_id: "n1".into(),
            share_id: "s1".into(),
        };
        let (new_state, _) = PeerAccessReducer::reduce(&state, &event).unwrap();
        assert_eq!(new_state.active_grants, 0);
    }
}

// ═══════════════════════════════════════════════════════════════════════════
// Sync Reducer Tests
// ═══════════════════════════════════════════════════════════════════════════

mod sync_reducer_tests {
    use super::*;
    use kinhive_backend::sync_reducer::{SyncEffect, SyncEvent, SyncReducer, SyncState};

    /// Spec: specs/sync-reconciliation.md § "Sync Lifecycle"
    #[test]
    fn idle_to_watching() {
        let state = SyncState::Idle;
        let event = SyncEvent::WatcherStarted {
            share_id: "s1".into(),
            root_path: "/tmp".into(),
        };
        let (new_state, effects) = SyncReducer::reduce(&state, &event).unwrap();
        assert_eq!(new_state, SyncState::Watching);
        assert!(effects.iter().any(
            |e| matches!(e, SyncEffect::RecordActivity { kind, .. } if kind == "WatcherStarted")
        ));
    }

    /// Spec: specs/sync-reconciliation.md § "Sync Lifecycle"
    #[test]
    fn idle_to_read_syncing() {
        let state = SyncState::Idle;
        let event = SyncEvent::ReadSyncStarted {
            share_id: "s1".into(),
            root_path: "/tmp".into(),
        };
        let (new_state, effects) = SyncReducer::reduce(&state, &event).unwrap();
        assert_eq!(
            new_state,
            SyncState::ReadSyncing {
                processed_items: 0,
                total_items: 0,
            }
        );
        assert!(effects.iter().any(
            |e| matches!(e, SyncEffect::RecordActivity { kind, .. } if kind == "ReadSyncStarted")
        ));
    }

    /// Spec: specs/sync-reconciliation.md § "Sync Lifecycle"
    #[test]
    fn watching_to_bidirectional() {
        let state = SyncState::Watching;
        let event = SyncEvent::ReadSyncStarted {
            share_id: "s1".into(),
            root_path: "/tmp".into(),
        };
        let (new_state, _) = SyncReducer::reduce(&state, &event).unwrap();
        assert_eq!(new_state, SyncState::Bidirectional);
    }

    /// Spec: specs/sync-reconciliation.md § "Sync Lifecycle"
    #[test]
    fn read_syncing_to_bidirectional() {
        let state = SyncState::ReadSyncing {
            processed_items: 5,
            total_items: 10,
        };
        let event = SyncEvent::WatcherStarted {
            share_id: "s1".into(),
            root_path: "/tmp".into(),
        };
        let (new_state, _) = SyncReducer::reduce(&state, &event).unwrap();
        assert_eq!(new_state, SyncState::Bidirectional);
    }

    /// Spec: specs/sync-reconciliation.md § "Sync Lifecycle"
    #[test]
    fn progress_update_in_read_syncing() {
        let state = SyncState::ReadSyncing {
            processed_items: 0,
            total_items: 0,
        };
        let event = SyncEvent::ProgressUpdated {
            share_id: "s1".into(),
            processed_items: 7,
            total_items: 20,
        };
        let (new_state, effects) = SyncReducer::reduce(&state, &event).unwrap();
        assert_eq!(
            new_state,
            SyncState::ReadSyncing {
                processed_items: 7,
                total_items: 20,
            }
        );
        assert!(effects.is_empty());
    }

    /// Spec: specs/sync-reconciliation.md § "Sync Lifecycle"
    #[test]
    fn progress_update_in_bidirectional_is_noop() {
        let state = SyncState::Bidirectional;
        let event = SyncEvent::ProgressUpdated {
            share_id: "s1".into(),
            processed_items: 5,
            total_items: 10,
        };
        let (new_state, _) = SyncReducer::reduce(&state, &event).unwrap();
        assert_eq!(new_state, SyncState::Bidirectional);
    }

    /// Spec: specs/sync-reconciliation.md § "Sync Lifecycle"
    #[test]
    fn watching_stopped_to_idle() {
        let state = SyncState::Watching;
        let (new_state, effects) = SyncReducer::reduce(
            &state,
            &SyncEvent::WatcherStopped {
                share_id: "s1".into(),
            },
        )
        .unwrap();
        assert_eq!(new_state, SyncState::Idle);
        assert!(effects.iter().any(
            |e| matches!(e, SyncEffect::RecordActivity { kind, .. } if kind == "WatcherStopped")
        ));
    }

    /// Spec: specs/sync-reconciliation.md § "Sync Lifecycle"
    #[test]
    fn read_sync_stopped_to_idle() {
        let state = SyncState::ReadSyncing {
            processed_items: 10,
            total_items: 10,
        };
        let (new_state, effects) = SyncReducer::reduce(
            &state,
            &SyncEvent::ReadSyncStopped {
                share_id: "s1".into(),
            },
        )
        .unwrap();
        assert_eq!(new_state, SyncState::Idle);
        assert!(effects.iter().any(
            |e| matches!(e, SyncEffect::RecordActivity { kind, .. } if kind == "ReadSyncStopped")
        ));
    }

    /// Spec: specs/sync-reconciliation.md § "Sync Lifecycle"
    #[test]
    fn bidirectional_watcher_stopped_becomes_read_syncing() {
        let state = SyncState::Bidirectional;
        let (new_state, _) = SyncReducer::reduce(
            &state,
            &SyncEvent::WatcherStopped {
                share_id: "s1".into(),
            },
        )
        .unwrap();
        assert_eq!(
            new_state,
            SyncState::ReadSyncing {
                processed_items: 0,
                total_items: 0,
            }
        );
    }

    /// Spec: specs/sync-reconciliation.md § "Sync Lifecycle"
    #[test]
    fn bidirectional_read_sync_stopped_becomes_watching() {
        let state = SyncState::Bidirectional;
        let (new_state, _) = SyncReducer::reduce(
            &state,
            &SyncEvent::ReadSyncStopped {
                share_id: "s1".into(),
            },
        )
        .unwrap();
        assert_eq!(new_state, SyncState::Watching);
    }

    /// Spec: specs/sync-reconciliation.md § "Sync Lifecycle"
    #[test]
    fn all_stopped_from_watching() {
        let state = SyncState::Watching;
        let (new_state, effects) = SyncReducer::reduce(
            &state,
            &SyncEvent::AllStopped {
                share_id: "s1".into(),
            },
        )
        .unwrap();
        assert_eq!(new_state, SyncState::Stopped);
        assert!(effects.iter().any(
            |e| matches!(e, SyncEffect::RecordActivity { kind, .. } if kind == "AllSyncStopped")
        ));
    }

    /// Spec: specs/sync-reconciliation.md § "Sync Lifecycle"
    #[test]
    fn all_stopped_from_read_syncing() {
        let state = SyncState::ReadSyncing {
            processed_items: 5,
            total_items: 10,
        };
        let (new_state, _) = SyncReducer::reduce(
            &state,
            &SyncEvent::AllStopped {
                share_id: "s1".into(),
            },
        )
        .unwrap();
        assert_eq!(new_state, SyncState::Stopped);
    }

    /// Spec: specs/sync-reconciliation.md § "Sync Lifecycle"
    #[test]
    fn all_stopped_from_bidirectional() {
        let state = SyncState::Bidirectional;
        let (new_state, _) = SyncReducer::reduce(
            &state,
            &SyncEvent::AllStopped {
                share_id: "s1".into(),
            },
        )
        .unwrap();
        assert_eq!(new_state, SyncState::Stopped);
    }

    /// Spec: specs/sync-reconciliation.md § "Sync Lifecycle"
    #[test]
    fn stopped_rejects_all_events() {
        let state = SyncState::Stopped;
        let events = vec![
            SyncEvent::WatcherStarted {
                share_id: "s1".into(),
                root_path: "/tmp".into(),
            },
            SyncEvent::ReadSyncStarted {
                share_id: "s1".into(),
                root_path: "/tmp".into(),
            },
            SyncEvent::WatcherStopped {
                share_id: "s1".into(),
            },
            SyncEvent::AllStopped {
                share_id: "s1".into(),
            },
        ];
        for event in &events {
            let err = SyncReducer::reduce(&state, event).unwrap_err();
            assert_eq!(err.message, "sync already stopped");
        }
    }

    /// Spec: specs/sync-reconciliation.md § "Sync Lifecycle"
    #[test]
    fn idle_ignores_partial_stop_events() {
        let state = SyncState::Idle;
        let stop_events = vec![
            SyncEvent::WatcherStopped {
                share_id: "s1".into(),
            },
            SyncEvent::ReadSyncStopped {
                share_id: "s1".into(),
            },
        ];
        for event in &stop_events {
            let (new_state, effects) = SyncReducer::reduce(&state, event).unwrap();
            assert_eq!(new_state, SyncState::Idle);
            assert!(effects.is_empty());
        }
    }

    /// Spec: specs/sync-reconciliation.md § "Sync Lifecycle"
    #[test]
    fn idle_all_stopped_transitions_to_stopped() {
        let state = SyncState::Idle;
        let (new_state, effects) = SyncReducer::reduce(
            &state,
            &SyncEvent::AllStopped {
                share_id: "s1".into(),
            },
        )
        .unwrap();
        assert_eq!(new_state, SyncState::Stopped);
        assert!(effects.iter().any(
            |e| matches!(e, SyncEffect::RecordActivity { kind, .. } if kind == "AllSyncStopped")
        ));
    }

    /// Spec: specs/sync-reconciliation.md § "Read-Only Mirror Sync Lifecycle"
    #[test]
    fn remove_share_stop_sequence_replays_to_stopped() {
        let initial = SyncState::Watching;
        let events = vec![
            SyncEvent::WatcherStopped {
                share_id: "s1".into(),
            },
            SyncEvent::AllStopped {
                share_id: "s1".into(),
            },
        ];
        let (final_state, _) = reduce_batch::<SyncReducer>(&initial, &events).unwrap();
        assert_eq!(final_state, SyncState::Stopped);
    }

    /// Spec: specs/sync-reconciliation.md § "Sync Lifecycle"
    #[test]
    fn full_lifecycle_batch() {
        let initial = SyncState::Idle;
        let events = vec![
            SyncEvent::WatcherStarted {
                share_id: "s1".into(),
                root_path: "/tmp".into(),
            },
            SyncEvent::ReadSyncStarted {
                share_id: "s1".into(),
                root_path: "/tmp".into(),
            },
            SyncEvent::ProgressUpdated {
                share_id: "s1".into(),
                processed_items: 10,
                total_items: 20,
            },
            SyncEvent::WatcherStopped {
                share_id: "s1".into(),
            },
            SyncEvent::ReadSyncStopped {
                share_id: "s1".into(),
            },
        ];
        let (final_state, _) = reduce_batch::<SyncReducer>(&initial, &events).unwrap();
        assert_eq!(final_state, SyncState::Idle);
    }
}

// ═══════════════════════════════════════════════════════════════════════════
// Phase A: Event Emission Coverage Tests (domain event construction)
// ═══════════════════════════════════════════════════════════════════════════
//
// These tests verify that the event helpers construct correct DomainEvent
// envelopes with proper stream_id and event_type values — the contract
// between the call sites and the event store.

mod event_emission_coverage_tests {
    use kinhive_backend::domain::events::DomainEvent;
    use kinhive_backend::domain::peer_reducer::PeerEvent;
    use kinhive_backend::domain::sync_reducer::SyncEvent;
    use kinhive_backend::domain::ticket_reducer::TicketEvent;
    use kinhive_backend::event_emitter::{peer_event, sync_event, ticket_event};

    /// Spec: specs/authorization.md § "Whitelist Enforcement"
    #[test]
    fn whitelisted_event_has_correct_stream_and_type() {
        let ev = peer_event(
            "node123",
            PeerEvent::Whitelisted {
                node_id: "node123".into(),
            },
        );
        assert_eq!(ev.stream_id(), "peer:node123");
        assert_eq!(ev.event_type(), "PeerWhitelisted");
    }

    /// Spec: specs/authorization.md § "Whitelist Enforcement"
    #[test]
    fn whitelist_revoked_event_has_correct_stream_and_type() {
        let ev = peer_event(
            "node123",
            PeerEvent::WhitelistRevoked {
                node_id: "node123".into(),
            },
        );
        assert_eq!(ev.stream_id(), "peer:node123");
        assert_eq!(ev.event_type(), "PeerWhitelistRevoked");
    }

    /// Spec: specs/sync-reconciliation.md § "Sync Lifecycle"
    #[test]
    fn watcher_started_event_has_correct_stream_and_type() {
        let ev = sync_event(
            "share1",
            SyncEvent::WatcherStarted {
                share_id: "share1".into(),
                root_path: "/data".into(),
            },
        );
        assert_eq!(ev.stream_id(), "sync:share1");
        assert_eq!(ev.event_type(), "WatcherStarted");
    }

    /// Spec: specs/sync-reconciliation.md § "Sync Lifecycle"
    #[test]
    fn read_sync_started_event_has_correct_stream_and_type() {
        let ev = sync_event(
            "share1",
            SyncEvent::ReadSyncStarted {
                share_id: "share1".into(),
                root_path: "/data".into(),
            },
        );
        assert_eq!(ev.stream_id(), "sync:share1");
        assert_eq!(ev.event_type(), "ReadSyncStarted");
    }

    /// Spec: specs/sync-reconciliation.md § "Sync Lifecycle"
    #[test]
    fn read_sync_stopped_event_has_correct_stream_and_type() {
        let ev = sync_event(
            "share1",
            SyncEvent::ReadSyncStopped {
                share_id: "share1".into(),
            },
        );
        assert_eq!(ev.stream_id(), "sync:share1");
        assert_eq!(ev.event_type(), "ReadSyncStopped");
    }

    /// Spec: specs/sync-reconciliation.md § "Sync Lifecycle"
    #[test]
    fn progress_updated_event_has_correct_stream_type_and_payload() {
        let ev = sync_event(
            "share1",
            SyncEvent::ProgressUpdated {
                share_id: "share1".into(),
                processed_items: 25,
                total_items: 100,
            },
        );
        assert_eq!(ev.stream_id(), "sync:share1");
        assert_eq!(ev.event_type(), "SyncProgressUpdated");

        let DomainEvent::Sync { event, .. } = &ev else {
            panic!("expected sync event");
        };
        let SyncEvent::ProgressUpdated {
            share_id,
            processed_items,
            total_items,
        } = event
        else {
            panic!("expected progress updated event");
        };

        assert_eq!(share_id, "share1");
        assert_eq!(*processed_items, 25);
        assert_eq!(*total_items, 100);

        let payload: serde_json::Value = serde_json::from_str(&ev.payload_json()).unwrap();
        assert_eq!(payload["ProgressUpdated"]["share_id"], "share1");
        assert_eq!(payload["ProgressUpdated"]["processed_items"], 25);
        assert_eq!(payload["ProgressUpdated"]["total_items"], 100);
    }

    /// Spec: specs/sync-reconciliation.md § "Sync Lifecycle"
    #[test]
    fn watcher_stopped_event_has_correct_stream_and_type() {
        let ev = sync_event(
            "share1",
            SyncEvent::WatcherStopped {
                share_id: "share1".into(),
            },
        );
        assert_eq!(ev.stream_id(), "sync:share1");
        assert_eq!(ev.event_type(), "WatcherStopped");
    }

    /// Spec: specs/sync-reconciliation.md § "Sync Lifecycle"
    #[test]
    fn all_stopped_event_has_correct_stream_and_type() {
        let ev = sync_event(
            "share1",
            SyncEvent::AllStopped {
                share_id: "share1".into(),
            },
        );
        assert_eq!(ev.stream_id(), "sync:share1");
        assert_eq!(ev.event_type(), "AllSyncStopped");
    }

    /// Spec: specs/ticket-lifecycle.md § "Ticket State Machine"
    #[test]
    fn ticket_expired_event_has_correct_stream_and_type() {
        let ev = ticket_event("t1", TicketEvent::Expired);
        assert_eq!(ev.stream_id(), "ticket:t1");
        assert_eq!(ev.event_type(), "TicketExpired");
    }

    /// Spec: specs/authorization.md § "Peer Grant Updates"
    #[test]
    fn grant_created_for_foreign_claim_has_correct_stream_and_type() {
        let ev = peer_event(
            "node789",
            PeerEvent::GrantCreated {
                node_id: "node789".into(),
                share_id: "share1".into(),
                capability: "Read".into(),
                entitlement_id: Some("ent1".into()),
                grant_id: kinhive_backend::services::window_service::new_grant_id(),
                epoch: 0,
            },
        );
        assert_eq!(ev.stream_id(), "peer:node789");
        assert_eq!(ev.event_type(), "GrantCreated");
    }

    /// Spec: specs/authorization.md § "Ticket Revocation Cascade"
    #[test]
    fn cascade_dedup_removes_duplicate_share_ids() {
        let mut sync_stopped_shares = vec![
            "share2".to_string(),
            "share1".to_string(),
            "share2".to_string(),
            "share1".to_string(),
        ];

        sync_stopped_shares.sort_unstable();
        sync_stopped_shares.dedup();

        assert_eq!(sync_stopped_shares, vec!["share1", "share2"]);
    }

    /// Spec: specs/authorization.md § "Whitelist Enforcement"
    #[test]
    fn peer_lifecycle_batch_constructs_correct_event_types() {
        // Simulates the event batch emitted during join_pipeline.import_and_start_sync
        let node_id = "peer_abc".to_string();
        let events: Vec<DomainEvent> = vec![
            peer_event(
                &node_id,
                PeerEvent::Whitelisted {
                    node_id: node_id.clone(),
                },
            ),
            peer_event(
                &node_id,
                PeerEvent::GrantCreated {
                    node_id: node_id.clone(),
                    share_id: "s1".into(),
                    capability: "Read".into(),
                    entitlement_id: Some("e1".into()),
                    grant_id: kinhive_backend::services::window_service::new_grant_id(),
                    epoch: 0,
                },
            ),
        ];
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].event_type(), "PeerWhitelisted");
        assert_eq!(events[1].event_type(), "GrantCreated");
        // All events are on the same stream
        assert!(events.iter().all(|e| e.stream_id() == "peer:peer_abc"));
    }

    /// Spec: specs/authorization.md § "Peer Revocation"
    #[test]
    fn peer_revocation_batch_constructs_correct_events() {
        // Simulates the event batch emitted during revoke_peer
        let node_id = "peer_xyz".to_string();
        let events: Vec<DomainEvent> = vec![
            peer_event(
                &node_id,
                PeerEvent::GrantRevoked {
                    node_id: node_id.clone(),
                    share_id: "s1".into(),
                },
            ),
            sync_event(
                "s1",
                SyncEvent::ReadSyncStopped {
                    share_id: "s1".into(),
                },
            ),
            peer_event(
                &node_id,
                PeerEvent::AllGrantsRevoked {
                    node_id: node_id.clone(),
                },
            ),
            peer_event(
                &node_id,
                PeerEvent::WhitelistRevoked {
                    node_id: node_id.clone(),
                },
            ),
        ];
        let event_types: Vec<&str> = events.iter().map(|e| e.event_type()).collect();
        assert_eq!(
            event_types,
            vec![
                "GrantRevoked",
                "ReadSyncStopped",
                "AllGrantsRevoked",
                "PeerWhitelistRevoked",
            ]
        );
    }

    /// Spec: specs/ticket-lifecycle.md § "Ticket State Machine"
    #[test]
    fn enforce_authorization_batch_includes_ticket_expired() {
        // Simulates the event batch emitted during enforce_authorization_once
        let events: Vec<DomainEvent> = vec![
            peer_event(
                "peer1",
                PeerEvent::GrantRevoked {
                    node_id: "peer1".into(),
                    share_id: "s1".into(),
                },
            ),
            sync_event(
                "s1",
                SyncEvent::ReadSyncStopped {
                    share_id: "s1".into(),
                },
            ),
            peer_event(
                "peer1",
                PeerEvent::WhitelistRevoked {
                    node_id: "peer1".into(),
                },
            ),
            ticket_event("t1", TicketEvent::Expired),
        ];
        assert_eq!(events.len(), 4);
        assert_eq!(events[3].event_type(), "TicketExpired");
        assert_eq!(events[3].stream_id(), "ticket:t1");
    }

    /// Spec: specs/sync-reconciliation.md § "Sync Lifecycle"
    #[test]
    fn bidirectional_sync_emits_both_sync_events() {
        // Simulates the events emitted during start_bidirectional_sync
        let share_id = "share_abc".to_string();
        let events: Vec<DomainEvent> = vec![
            sync_event(
                &share_id,
                SyncEvent::ReadSyncStarted {
                    share_id: share_id.clone(),
                    root_path: "/data/share".into(),
                },
            ),
            sync_event(
                &share_id,
                SyncEvent::WatcherStarted {
                    share_id: share_id.clone(),
                    root_path: "/data/share".into(),
                },
            ),
        ];
        assert_eq!(events[0].event_type(), "ReadSyncStarted");
        assert_eq!(events[1].event_type(), "WatcherStarted");
        assert!(events.iter().all(|e| e.stream_id() == "sync:share_abc"));
    }

    /// Spec: specs/authorization.md § "Whitelist Enforcement"
    #[test]
    fn payload_json_round_trips_for_all_phase_a_event_types() {
        let events: Vec<DomainEvent> = vec![
            peer_event(
                "n1",
                PeerEvent::Whitelisted {
                    node_id: "n1".into(),
                },
            ),
            peer_event(
                "n1",
                PeerEvent::WhitelistRevoked {
                    node_id: "n1".into(),
                },
            ),
            sync_event(
                "s1",
                SyncEvent::WatcherStarted {
                    share_id: "s1".into(),
                    root_path: "/tmp".into(),
                },
            ),
            sync_event(
                "s1",
                SyncEvent::ReadSyncStarted {
                    share_id: "s1".into(),
                    root_path: "/tmp".into(),
                },
            ),
            sync_event(
                "s1",
                SyncEvent::ReadSyncStopped {
                    share_id: "s1".into(),
                },
            ),
            sync_event(
                "s1",
                SyncEvent::WatcherStopped {
                    share_id: "s1".into(),
                },
            ),
            sync_event(
                "s1",
                SyncEvent::AllStopped {
                    share_id: "s1".into(),
                },
            ),
            peer_event(
                "n1",
                PeerEvent::GrantCreated {
                    node_id: "n1".into(),
                    share_id: "s1".into(),
                    capability: "Read".into(),
                    entitlement_id: Some("e1".into()),
                    grant_id: kinhive_backend::services::window_service::new_grant_id(),
                    epoch: 0,
                },
            ),
            ticket_event("t1", TicketEvent::Expired),
        ];
        // All payloads should be valid non-empty JSON
        for ev in &events {
            let json = ev.payload_json();
            assert!(!json.is_empty(), "empty payload for {}", ev.event_type());
            let parsed: serde_json::Value = serde_json::from_str(&json).unwrap_or_else(|e| {
                panic!("invalid JSON for {}: {e}\nJSON: {json}", ev.event_type())
            });
            assert!(parsed.is_object() || parsed.is_string());
        }
    }

    /// Spec: specs/ticket-lifecycle.md § "Ticket Expiry Cleanup"
    #[test]
    fn entitlement_expired_event_round_trips() {
        let event = TicketEvent::EntitlementExpired {
            entitlement_id: "e1".into(),
        };
        let envelope = ticket_event("t1", event.clone());
        assert_eq!(envelope.event_type(), "EntitlementExpired");
        let decoded: TicketEvent = serde_json::from_str(&envelope.payload_json()).unwrap();
        assert_eq!(decoded, event);
    }
}

// ── Trust State per-Space resolution tests ───────────────────────────────────

mod trust_state_tests {
    use kinhive_backend::reducer::DomainReducer;
    use kinhive_backend::trust_reducer::{
        TrustCaps, TrustEffect, TrustEvent, TrustGrant, TrustReducer, TrustState, is_wildcard_space,
    };
    use std::collections::HashMap;

    fn caps(discover: bool, sync: bool) -> TrustCaps {
        TrustCaps {
            can_discover: discover,
            can_sync_from: sync,
        }
    }

    fn grant(caps: TrustCaps) -> TrustGrant {
        TrustGrant {
            capabilities: caps,
            bundle_id: None,
        }
    }

    fn granted(space_id: &str, caps: TrustCaps) -> TrustEvent {
        TrustEvent::SpaceTrustGranted {
            granter_node_id: "granter".into(),
            grantee_node_id: "grantee".into(),
            space_id: space_id.into(),
            capabilities: caps,
        }
    }

    fn reduce(state: &TrustState, event: &TrustEvent) -> (TrustState, Vec<TrustEffect>) {
        TrustReducer::reduce(state, event).expect("reduce")
    }

    /// Spec: specs/authorization.md § "Per-Space Independence" [TRUST-005]
    #[test]
    fn effective_caps_are_exact_space() {
        let state = TrustState {
            grants: HashMap::from([("space_x".into(), grant(caps(true, true)))]),
            include_in_new_spaces: false,
        };
        let eff = state.effective_caps("space_x");
        assert!(eff.can_discover);
        assert!(eff.can_sync_from);
        // A grant for one Space resolves nothing on another.
        assert_eq!(state.effective_caps("space_y"), TrustCaps::none());
    }

    /// Spec: specs/authorization.md § "Per-Space Independence" [TRUST-005]
    #[test]
    fn effective_caps_never_resolve_the_wildcard_key() {
        let state = TrustState {
            grants: HashMap::from([
                ("space_x".into(), grant(caps(false, true))),
                ("*".into(), grant(caps(true, true))),
            ]),
            include_in_new_spaces: false,
        };
        // The retired key widens nothing, not even the Space it sits beside.
        assert_eq!(state.effective_caps("space_x"), caps(false, true));
        // Nor is it a capability set of its own.
        assert_eq!(state.effective_caps("*"), TrustCaps::none());
        assert!(is_wildcard_space("*"));
        assert!(!is_wildcard_space("space_x"));
    }

    /// Spec: specs/authorization.md § "Per-Space Independence" [TRUST-005]
    #[test]
    fn wildcard_grant_and_update_events_are_ignored() {
        let (state, effects) = reduce(&TrustState::empty(), &granted("*", caps(true, true)));
        assert!(state.grants.is_empty());
        assert!(effects.is_empty());

        let update = TrustEvent::SpaceTrustUpdated {
            granter_node_id: "granter".into(),
            grantee_node_id: "grantee".into(),
            space_id: "*".into(),
            capabilities: caps(true, true),
        };
        let (state, effects) = reduce(&TrustState::empty(), &update);
        assert!(state.grants.is_empty());
        assert!(effects.is_empty());
    }

    /// Spec: specs/authorization.md § "Per-Space Independence" [TRUST-005]
    #[test]
    fn a_wildcard_event_leaves_exact_grants_untouched() {
        let state = TrustState {
            grants: HashMap::from([("space_x".into(), grant(caps(true, false)))]),
            include_in_new_spaces: false,
        };
        let (next, effects) = reduce(&state, &granted("*", caps(true, true)));
        assert_eq!(next, state);
        assert!(effects.is_empty());
        assert_eq!(next.effective_caps("space_y"), TrustCaps::none());
    }

    /// Spec: specs/authorization.md § "Per-Space Independence"
    #[test]
    fn has_any_trust() {
        let empty = TrustState::empty();
        assert!(!empty.has_any_trust());

        let with_grant = TrustState {
            grants: HashMap::from([("space_x".into(), grant(caps(true, true)))]),
            include_in_new_spaces: false,
        };
        assert!(with_grant.has_any_trust());

        // All-false caps means no trust
        let with_none = TrustState {
            grants: HashMap::from([("space_x".into(), grant(caps(false, false)))]),
            include_in_new_spaces: false,
        };
        assert!(!with_none.has_any_trust());
    }
}

// ── Constraint update event shapes ───────────────────────────────────────────

mod ticket_constraint_update_tests {
    use super::*;
    use kinhive_backend::ticket_policy::TicketConstraint;
    use kinhive_backend::ticket_reducer::{TicketEffect, TicketEvent, TicketReducer, TicketState};

    fn pending(use_count: u64, max_uses: u64, entitlement_count: u64) -> TicketState {
        TicketState::Pending {
            use_count,
            max_uses,
            entitlement_count,
        }
    }

    /// Spec: specs/ticket-lifecycle.md § "Ticket Constraint Updates" [TLC-001]
    #[test]
    fn constraints_updated_full_set_replaces_max_uses() {
        let state = pending(1, 3, 2);
        let event = TicketEvent::ConstraintsUpdated {
            new_max_uses: Some(1),
            constraints: Some(vec![TicketConstraint::MaxUses { max: 1 }]),
        };
        let (new_state, effects) = TicketReducer::reduce(&state, &event).unwrap();
        assert_eq!(new_state, pending(1, 1, 2));
        assert!(
            effects
                .iter()
                .any(|e| matches!(e, TicketEffect::UpdateCedarPolicy { .. }))
        );
    }

    /// Spec: specs/ticket-lifecycle.md § "Ticket Constraint Updates" [TLC-001]
    #[test]
    fn constraints_updated_full_set_without_max_uses_defaults_to_one() {
        let state = pending(1, 3, 2);
        let event = TicketEvent::ConstraintsUpdated {
            new_max_uses: None,
            constraints: Some(vec![TicketConstraint::ExpiresAfter { duration_secs: 60 }]),
        };
        let (new_state, _) = TicketReducer::reduce(&state, &event).unwrap();
        assert_eq!(new_state, pending(1, 1, 2));
    }

    /// Spec: specs/ticket-lifecycle.md § "Ticket Constraint Updates" [TLC-002]
    #[test]
    fn constraints_updated_legacy_payload_decodes_as_max_uses_only() {
        let json = r#"{"ConstraintsUpdated":{"new_max_uses":10}}"#;
        let event: TicketEvent = serde_json::from_str(json).unwrap();
        assert_eq!(
            event,
            TicketEvent::ConstraintsUpdated {
                new_max_uses: Some(10),
                constraints: None,
            }
        );
    }

    /// Spec: specs/ticket-lifecycle.md § "Ticket Constraint Updates" [TLC-002]
    #[test]
    fn constraints_updated_full_set_payload_round_trips() {
        let event = TicketEvent::ConstraintsUpdated {
            new_max_uses: Some(1),
            constraints: Some(vec![
                TicketConstraint::MaxUses { max: 1 },
                TicketConstraint::ExpiresAfter { duration_secs: 600 },
            ]),
        };
        let json = serde_json::to_string(&event).unwrap();
        let decoded: TicketEvent = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, event);
    }
}
