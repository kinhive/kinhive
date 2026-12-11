//! Integration tests for the projection cache layer.

use std::path::Path;

use anyhow::Result;
use iroh::SecretKey;
use kinhive_backend::auth::AuthHook;
use kinhive_backend::create_app_with_state;
use kinhive_backend::event_emitter::{emit_strict, peer_event, ticket_event};
use kinhive_backend::event_store::EventRecord;
use kinhive_backend::event_store::Snapshot;
use kinhive_backend::events::DomainEvent;
use kinhive_backend::peer_grant_store::GrantCapability;
use kinhive_backend::peer_reducer::{PeerAccessState, PeerEvent};
use kinhive_backend::ticket_policy::{TicketConstraint, TicketStatus};
use kinhive_backend::ticket_reducer::{TicketEvent, TicketState};
use kinhive_backend::ticket_store::SqliteTicketStore;
use tempfile::{TempDir, tempdir};

async fn fresh_store() -> Result<(SqliteTicketStore, TempDir)> {
    let dir = tempdir()?;
    let store = SqliteTicketStore::load(dir.path().join("tickets.sqlite3")).await?;
    Ok((store, dir))
}

async fn append_domain_events(store: &SqliteTicketStore, events: &[DomainEvent]) -> Result<()> {
    let records: Vec<EventRecord> = events
        .iter()
        .map(|event| EventRecord {
            stream_id: event.stream_id(),
            event_type: event.event_type().to_string(),
            payload: event.payload_json(),
            metadata: None,
        })
        .collect();
    store.append_events(&records).await?;
    Ok(())
}

fn make_peer_id(seed: u8) -> iroh::EndpointId {
    SecretKey::from_bytes(&[seed; 32]).public()
}

/// Spec: specs/ticket-lifecycle.md § "Ticket State Machine"
#[tokio::test]
async fn ticket_state_cache_matches_projected_ticket_after_rebuild() -> Result<()> {
    let (store, _dir) = fresh_store().await?;
    let ticket_id = "ticket-projection-1";

    let events = vec![
        ticket_event(
            ticket_id,
            TicketEvent::Issued {
                ticket_id: ticket_id.to_string(),
                share_id: "share-1".to_string(),
                mode: "Read".to_string(),
                ticket: format!("ticket-string-{ticket_id}"),
                created_at: "2026-01-01T00:00:00Z".to_string(),
                expires_at: None,
                constraints: vec![TicketConstraint::MaxUses { max: 2 }],
                cedar_policy: Some("permit(principal, action, resource);".to_string()),
                entitlement_count: 1,
                max_uses_per_entitlement: 2,
                link_expires_at: None,
            },
        ),
        ticket_event(
            ticket_id,
            TicketEvent::EntitlementCreated {
                entitlement_id: "ent-1".to_string(),
                max_uses: 2,
                link_expires_at: None,
            },
        ),
        ticket_event(
            ticket_id,
            TicketEvent::ConsumerBound {
                consumer_peer_id: "peer-a".to_string(),
            },
        ),
        ticket_event(
            ticket_id,
            TicketEvent::EntitlementClaimed {
                entitlement_id: "ent-1".to_string(),
                claimer_node_id: "peer-a".to_string(),
            },
        ),
        ticket_event(
            ticket_id,
            TicketEvent::ConsumerBound {
                consumer_peer_id: "peer-b".to_string(),
            },
        ),
    ];
    append_domain_events(&store, &events).await?;

    assert!(
        store
            .load_ticket_state_cache(&format!("ticket:{ticket_id}"))
            .await?
            .is_none()
    );

    assert_eq!(store.rebuild_ticket_state_cache().await?, 1);
    assert_eq!(
        store.get_ticket_status(ticket_id).await?,
        Some(TicketStatus::Claimed)
    );

    let cached = store
        .load_ticket_state_cache(&format!("ticket:{ticket_id}"))
        .await?
        .expect("ticket cache row");
    assert_eq!(
        cached.state,
        TicketState::Claimed {
            use_count: 2,
            max_uses: 2,
        }
    );

    let issued = store
        .get_projected_issued_ticket(ticket_id)
        .await?
        .expect("projected issued ticket");
    assert_eq!(issued.status, TicketStatus::Claimed);
    assert_eq!(issued.use_count, 2);

    Ok(())
}

/// Spec: specs/ticket-lifecycle.md § "Ticket State Machine"
#[tokio::test]
async fn emit_refreshes_ticket_projection_cache_for_claimed_streams() -> Result<()> {
    let (store, _dir) = fresh_store().await?;
    let ticket_id = "ticket-projection-live";

    emit_strict(
        &store,
        &[
            ticket_event(
                ticket_id,
                TicketEvent::Issued {
                    ticket_id: ticket_id.to_string(),
                    share_id: "share-1".to_string(),
                    mode: "Read".to_string(),
                    ticket: format!("ticket-string-{ticket_id}"),
                    created_at: "2026-01-02T00:00:00Z".to_string(),
                    expires_at: Some("2026-01-03T00:00:00Z".to_string()),
                    constraints: vec![TicketConstraint::MaxUses { max: 1 }],
                    cedar_policy: Some("permit(principal, action, resource);".to_string()),
                    entitlement_count: 1,
                    max_uses_per_entitlement: 1,
                    link_expires_at: None,
                },
            ),
            ticket_event(
                ticket_id,
                TicketEvent::EntitlementCreated {
                    entitlement_id: "ent-live".to_string(),
                    max_uses: 1,
                    link_expires_at: None,
                },
            ),
            ticket_event(
                ticket_id,
                TicketEvent::ConsumerBound {
                    consumer_peer_id: "peer-live".to_string(),
                },
            ),
            ticket_event(
                ticket_id,
                TicketEvent::EntitlementClaimed {
                    entitlement_id: "ent-live".to_string(),
                    claimer_node_id: "peer-live".to_string(),
                },
            ),
        ],
    )
    .await?;

    let cached = store
        .load_ticket_state_cache(&format!("ticket:{ticket_id}"))
        .await?
        .expect("live ticket cache row");
    assert_eq!(
        cached.state,
        TicketState::Claimed {
            use_count: 1,
            max_uses: 1,
        }
    );

    Ok(())
}

/// Spec: specs/ticket-lifecycle.md § "Ticket Issuance"
#[tokio::test]
async fn projected_issued_ticket_contains_full_event_backed_store_fields() -> Result<()> {
    let (store, _dir) = fresh_store().await?;
    let ticket_id = "ticket-projection-full";
    let created_at = "2099-02-01T10:00:00Z";
    let expires_at = "2099-02-02T10:00:00Z";
    let constraints = vec![
        TicketConstraint::MaxUses { max: 3 },
        TicketConstraint::ExpiresAfter {
            duration_secs: 86_400,
        },
    ];
    let cedar_policy = "permit(principal, action, resource) when { context.useCount < 3 };";

    emit_strict(
        &store,
        &[
            ticket_event(
                ticket_id,
                TicketEvent::Issued {
                    ticket_id: ticket_id.to_string(),
                    share_id: "share-projected".to_string(),
                    mode: "Write".to_string(),
                    ticket: "ticket://projection-full".to_string(),
                    created_at: created_at.to_string(),
                    expires_at: Some(expires_at.to_string()),
                    constraints: constraints.clone(),
                    cedar_policy: Some(cedar_policy.to_string()),
                    entitlement_count: 1,
                    max_uses_per_entitlement: 3,
                    link_expires_at: None,
                },
            ),
            ticket_event(
                ticket_id,
                TicketEvent::EntitlementCreated {
                    entitlement_id: "ent-projected".to_string(),
                    max_uses: 3,
                    link_expires_at: None,
                },
            ),
            ticket_event(
                ticket_id,
                TicketEvent::ConsumerBound {
                    consumer_peer_id: "peer-projected".to_string(),
                },
            ),
        ],
    )
    .await?;

    let projected = store
        .get_projected_issued_ticket(ticket_id)
        .await?
        .expect("projected issued ticket");
    assert_eq!(projected.id, ticket_id);
    assert_eq!(projected.share_id, "share-projected");
    assert_eq!(projected.mode, "Write");
    assert_eq!(projected.ticket, "ticket://projection-full");
    assert_eq!(projected.status, TicketStatus::Pending);
    assert_eq!(projected.created_at, created_at);
    assert_eq!(projected.expires_at.as_deref(), Some(expires_at));
    assert_eq!(projected.use_count, 1);
    assert_eq!(projected.constraints, constraints);
    assert_eq!(projected.cedar_policy.as_deref(), Some(cedar_policy));

    let listed = store.list_projected_issued_tickets().await?;
    assert_eq!(listed.len(), 1);
    let listed_ticket = &listed[0];
    assert_eq!(listed_ticket.id, projected.id);
    assert_eq!(listed_ticket.ticket, projected.ticket);
    assert_eq!(listed_ticket.created_at, projected.created_at);
    assert_eq!(listed_ticket.expires_at, projected.expires_at);
    assert_eq!(listed_ticket.constraints, projected.constraints);
    assert_eq!(listed_ticket.cedar_policy, projected.cedar_policy);

    Ok(())
}

/// Spec: specs/authorization.md § "Entitlement Claim Flow"
#[tokio::test]
async fn projected_entitlements_materialize_claims_revokes_and_consumer_counts() -> Result<()> {
    let (store, _dir) = fresh_store().await?;
    let ticket_id = "ticket-entitlements-1";

    emit_strict(
        &store,
        &[
            ticket_event(
                ticket_id,
                TicketEvent::Issued {
                    ticket_id: ticket_id.to_string(),
                    share_id: "share-1".to_string(),
                    mode: "Read".to_string(),
                    ticket: "ticket://entitlements".to_string(),
                    created_at: "2026-01-03T00:00:00Z".to_string(),
                    expires_at: None,
                    constraints: vec![TicketConstraint::MaxUses { max: 3 }],
                    cedar_policy: None,
                    entitlement_count: 2,
                    max_uses_per_entitlement: 3,
                    link_expires_at: None,
                },
            ),
            ticket_event(
                ticket_id,
                TicketEvent::EntitlementCreated {
                    entitlement_id: "ent-1".to_string(),
                    max_uses: 1,
                    link_expires_at: None,
                },
            ),
            ticket_event(
                ticket_id,
                TicketEvent::EntitlementCreated {
                    entitlement_id: "ent-2".to_string(),
                    max_uses: 2,
                    link_expires_at: None,
                },
            ),
            ticket_event(
                ticket_id,
                TicketEvent::EntitlementClaimed {
                    entitlement_id: "ent-1".to_string(),
                    claimer_node_id: "peer-a".to_string(),
                },
            ),
            ticket_event(
                ticket_id,
                TicketEvent::EntitlementRevoked {
                    entitlement_id: "ent-2".to_string(),
                },
            ),
            ticket_event(
                ticket_id,
                TicketEvent::ConsumerBound {
                    consumer_peer_id: "peer-a".to_string(),
                },
            ),
            ticket_event(
                ticket_id,
                TicketEvent::ConsumerBound {
                    consumer_peer_id: "peer-b".to_string(),
                },
            ),
            ticket_event(
                ticket_id,
                TicketEvent::ConsumerBound {
                    consumer_peer_id: "peer-a".to_string(),
                },
            ),
        ],
    )
    .await?;

    let entitlements = store.projected_entitlements_for_ticket(ticket_id).await?;
    assert_eq!(entitlements.len(), 2);

    let ent_1 = store
        .projected_entitlement_by_id("ent-1")
        .await?
        .expect("ent-1 should materialize");
    assert_eq!(ent_1.status, TicketStatus::Claimed);
    assert_eq!(ent_1.grantee_node_id.as_deref(), Some("peer-a"));
    assert_eq!(ent_1.use_count, 1);

    let ent_2 = store
        .projected_entitlement_by_id("ent-2")
        .await?
        .expect("ent-2 should materialize");
    assert_eq!(ent_2.status, TicketStatus::Revoked);
    assert!(ent_2.grantee_node_id.is_none());

    assert_eq!(store.projected_consumer_count(ticket_id).await?, 2);
    assert!(
        store
            .projected_consumer_binding_exists(ticket_id, "peer-a")
            .await?
    );
    assert!(
        !store
            .projected_consumer_binding_exists(ticket_id, "peer-z")
            .await?
    );

    Ok(())
}

/// Spec: specs/ticket-lifecycle.md § "Invite Link Lifetime" [TLC-004]
#[tokio::test]
async fn two_invites_on_one_ticket_project_their_own_event_times() -> Result<()> {
    let (store, _dir) = fresh_store().await?;
    let ticket_id = "ticket-entitlement-created-at";

    emit_strict(
        &store,
        &[ticket_event(
            ticket_id,
            TicketEvent::Issued {
                ticket_id: ticket_id.to_string(),
                share_id: "share-1".to_string(),
                mode: "Read".to_string(),
                ticket: "ticket://created-at".to_string(),
                created_at: "2026-01-01T00:00:00Z".to_string(),
                expires_at: None,
                constraints: vec![TicketConstraint::MaxUses { max: 1 }],
                cedar_policy: None,
                entitlement_count: 2,
                max_uses_per_entitlement: 1,
                link_expires_at: None,
            },
        )],
    )
    .await?;

    // Separate appends: the envelope clock has millisecond resolution, so the
    // two invites must land in different milliseconds for the check below.
    for entitlement_id in ["ent-first", "ent-second"] {
        emit_strict(
            &store,
            &[ticket_event(
                ticket_id,
                TicketEvent::EntitlementCreated {
                    entitlement_id: entitlement_id.to_string(),
                    max_uses: 1,
                    link_expires_at: None,
                },
            )],
        )
        .await?;
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }

    let stored = store
        .load_stream(&format!("ticket:{ticket_id}"), None)
        .await?;
    let event_times: Vec<&str> = stored
        .iter()
        .filter(|event| event.event_type == "EntitlementCreated")
        .map(|event| event.created_at.as_str())
        .collect();
    assert_eq!(event_times.len(), 2, "both invites were appended");
    assert_ne!(
        event_times[0], event_times[1],
        "the two invites landed in different milliseconds"
    );

    let projected = store.projected_entitlements_for_ticket(ticket_id).await?;
    for (entitlement_id, event_time) in ["ent-first", "ent-second"].iter().zip(&event_times) {
        let entitlement = projected
            .iter()
            .find(|entitlement| entitlement.entitlement_id == *entitlement_id)
            .expect("invite should materialize");
        assert_eq!(
            entitlement.created_at, *event_time,
            "{entitlement_id} must carry its own event time"
        );
        assert_ne!(
            entitlement.created_at, "2026-01-01T00:00:00Z",
            "{entitlement_id} must not inherit the ticket's creation time"
        );
    }

    Ok(())
}

/// Spec: specs/authorization.md § "Whitelist Enforcement"
#[tokio::test]
async fn projected_peer_access_filters_active_grants_across_queries() -> Result<()> {
    let (store, _dir) = fresh_store().await?;

    emit_strict(
        &store,
        &[
            peer_event(
                "peer-a",
                PeerEvent::GrantCreated {
                    node_id: "peer-a".to_string(),
                    share_id: "share-1".to_string(),
                    capability: "Read".to_string(),
                    entitlement_id: Some("ent-1".to_string()),
                    grant_id: kinhive_backend::services::window_service::new_grant_id(),
                    epoch: 0,
                },
            ),
            peer_event(
                "peer-a",
                PeerEvent::GrantCreated {
                    node_id: "peer-a".to_string(),
                    share_id: "share-2".to_string(),
                    capability: "Write".to_string(),
                    entitlement_id: Some("ent-2".to_string()),
                    grant_id: kinhive_backend::services::window_service::new_grant_id(),
                    epoch: 0,
                },
            ),
            peer_event(
                "peer-a",
                PeerEvent::GrantRevoked {
                    node_id: "peer-a".to_string(),
                    share_id: "share-1".to_string(),
                },
            ),
            peer_event(
                "peer-b",
                PeerEvent::GrantCreated {
                    node_id: "peer-b".to_string(),
                    share_id: "share-1".to_string(),
                    capability: "Read".to_string(),
                    entitlement_id: Some("ent-3".to_string()),
                    grant_id: kinhive_backend::services::window_service::new_grant_id(),
                    epoch: 0,
                },
            ),
        ],
    )
    .await?;

    let node_a = store.projected_peer_grants_for_node("peer-a").await?;
    assert_eq!(node_a.len(), 1);
    assert_eq!(node_a[0].share_id, "share-2");
    assert_eq!(node_a[0].capability, GrantCapability::Write);

    let share_1 = store.projected_peer_grants_for_share("share-1").await?;
    assert_eq!(share_1.len(), 1);
    assert_eq!(share_1[0].node_id, "peer-b");

    let by_entitlement = store
        .projected_peer_grants_by_entitlement_ids(&["ent-2".to_string(), "ent-3".to_string()])
        .await?;
    assert_eq!(by_entitlement.len(), 2);
    assert!(
        store
            .projected_share_has_active_peer_grant("share-2", "peer-a")
            .await?
    );
    assert!(
        !store
            .projected_share_has_active_peer_grant("share-1", "peer-a")
            .await?
    );

    Ok(())
}

/// Spec: specs/authorization.md § "Peer Labels" [PEERLABEL-002]
#[tokio::test]
async fn peer_label_survives_a_projection_rebuild() -> Result<()> {
    let dir = tempdir()?;
    let (_router, handles, state) =
        create_app_with_state(dir.path().to_path_buf(), AuthHook::new()).await?;

    let peer_id = make_peer_id(13);
    let peer_id_str = peer_id.to_string();

    append_domain_events(
        &state.ticket_store,
        &[
            peer_event(
                peer_id_str.clone(),
                PeerEvent::GrantCreated {
                    node_id: peer_id_str.clone(),
                    share_id: "share-1".to_string(),
                    capability: "read".to_string(),
                    entitlement_id: Some("ent-1".to_string()),
                    grant_id: kinhive_backend::services::window_service::new_grant_id(),
                    epoch: 0,
                },
            ),
            peer_event(
                peer_id_str.clone(),
                PeerEvent::Labelled {
                    label: Some("Laptop Ani".to_string()),
                },
            ),
        ],
    )
    .await?;

    // The label is only ever in the event log at this point: the projection
    // cache is written by the rebuild below, so a value that survives it was
    // replayed from the peer stream rather than read from a side table.
    assert_eq!(
        state
            .ticket_store
            .load_peer_access_state(&peer_id_str)
            .await?
            .and_then(|state| state.label),
        None
    );

    assert_eq!(state.ticket_store.rebuild_peer_state_cache().await?, 1);

    let cached = state
        .ticket_store
        .load_peer_state_cache(&format!("peer:{peer_id_str}"))
        .await?
        .expect("peer cache row");
    assert_eq!(cached.state.label.as_deref(), Some("Laptop Ani"));
    assert_eq!(cached.state.active_grants, 1);

    handles.close().await;
    Ok(())
}

/// Spec: specs/authorization.md § "Whitelist Enforcement"
#[tokio::test]
async fn peer_state_cache_matches_projected_grants_and_auth_after_rebuild() -> Result<()> {
    let dir = tempdir()?;
    let (_router, handles, state) =
        create_app_with_state(dir.path().to_path_buf(), AuthHook::new()).await?;

    let peer_id = make_peer_id(11);
    let peer_id_str = peer_id.to_string();

    append_domain_events(
        &state.ticket_store,
        &[
            peer_event(
                peer_id_str.clone(),
                PeerEvent::GrantCreated {
                    node_id: peer_id_str.clone(),
                    share_id: "share-1".to_string(),
                    capability: "read".to_string(),
                    entitlement_id: Some("ent-1".to_string()),
                    grant_id: kinhive_backend::services::window_service::new_grant_id(),
                    epoch: 0,
                },
            ),
            peer_event(
                peer_id_str.clone(),
                PeerEvent::Whitelisted {
                    node_id: peer_id_str.clone(),
                },
            ),
        ],
    )
    .await?;

    assert_eq!(state.ticket_store.rebuild_peer_state_cache().await?, 1);

    let cached = state
        .ticket_store
        .load_peer_state_cache(&format!("peer:{peer_id_str}"))
        .await?
        .expect("peer cache row");
    assert_eq!(
        cached.state,
        PeerAccessState {
            active_grants: 1,
            whitelisted: true,
            label: None,
        }
    );
    assert_eq!(
        state
            .ticket_store
            .projected_peer_grants_for_node(&peer_id_str)
            .await?
            .len(),
        1
    );
    assert_eq!(
        state
            .ticket_store
            .list_projected_peers_with_grants()
            .await?,
        vec![peer_id_str.clone()]
    );
    state
        .ticket_store
        .rebuild_auth_whitelist_from_peer_state_cache(&state.auth)
        .await?;
    assert!(state.auth.is_allowed(&peer_id));

    handles.close().await;
    Ok(())
}

/// Spec: specs/authorization.md § "Whitelist Enforcement"
#[tokio::test]
async fn startup_rebuilds_auth_whitelist_from_event_log_with_empty_projected_grants() -> Result<()>
{
    let dir = tempdir()?;
    seed_peer_projection_events(dir.path(), make_peer_id(12)).await?;

    let (_router, handles, state) =
        create_app_with_state(dir.path().to_path_buf(), AuthHook::new()).await?;

    let peer_id = make_peer_id(12);
    let peer_id_str = peer_id.to_string();
    assert_eq!(
        state
            .ticket_store
            .projected_peer_grants_for_node(&peer_id_str)
            .await?
            .len(),
        0
    );
    assert_eq!(state.auth.peer_count(), 1);
    assert!(state.auth.is_allowed(&peer_id));

    let cached = state
        .ticket_store
        .load_peer_state_cache(&format!("peer:{peer_id_str}"))
        .await?
        .expect("peer cache row after startup");
    assert!(cached.state.whitelisted);

    handles.close().await;
    Ok(())
}

/// Spec: specs/authorization.md § "Whitelist Enforcement"
#[tokio::test]
async fn large_peer_streams_save_snapshots_after_threshold() -> Result<()> {
    let (store, _dir) = fresh_store().await?;
    let peer_id = make_peer_id(13).to_string();
    let stream_id = format!("peer:{peer_id}");

    let initial_events: Vec<DomainEvent> = (0..101)
        .map(|_| {
            peer_event(
                peer_id.clone(),
                PeerEvent::Whitelisted {
                    node_id: peer_id.clone(),
                },
            )
        })
        .collect();
    append_domain_events(&store, &initial_events).await?;

    assert_eq!(store.rebuild_peer_state_cache().await?, 1);
    let first_snapshot = store
        .load_snapshot(&stream_id)
        .await?
        .expect("snapshot after threshold");
    assert_eq!(first_snapshot.last_sequence, 101);

    append_domain_events(
        &store,
        &[peer_event(
            peer_id.clone(),
            PeerEvent::Whitelisted {
                node_id: peer_id.clone(),
            },
        )],
    )
    .await?;

    assert_eq!(store.rebuild_peer_state_cache().await?, 1);
    let second_snapshot: Snapshot = store
        .load_snapshot(&stream_id)
        .await?
        .expect("updated snapshot after tail replay");
    assert_eq!(second_snapshot.last_sequence, 102);

    let cached = store
        .load_peer_state_cache(&stream_id)
        .await?
        .expect("peer cache row after snapshot replay");
    assert!(cached.state.whitelisted);

    Ok(())
}

async fn seed_peer_projection_events(data_dir: &Path, peer_id: iroh::EndpointId) -> Result<()> {
    let store = SqliteTicketStore::load(data_dir.join("tickets.sqlite3")).await?;
    let peer_id_str = peer_id.to_string();
    append_domain_events(
        &store,
        &[peer_event(
            peer_id_str.clone(),
            PeerEvent::Whitelisted {
                node_id: peer_id_str.clone(),
            },
        )],
    )
    .await?;
    Ok(())
}

// ── Per-space directional trust tests ────────────────────────────────────────

/// Spec: specs/authorization.md § "Directional Trust Model"
#[tokio::test]
async fn space_trust_grant_and_revoke_lifecycle() -> Result<()> {
    use kinhive_backend::event_emitter::trust_event;
    use kinhive_backend::trust_reducer::{TrustCaps, TrustEvent};

    let (store, _dir) = fresh_store().await?;

    let granter = "node_alice";
    let grantee = "node_carol";
    let space_x = "space_x";
    let space_y = "space_y";
    let pair_id = format!("{granter}:{grantee}");

    // Grant trust for space_x and space_y
    append_domain_events(
        &store,
        &[
            trust_event(
                pair_id.clone(),
                TrustEvent::SpaceTrustGranted {
                    granter_node_id: granter.into(),
                    grantee_node_id: grantee.into(),
                    space_id: space_x.into(),
                    capabilities: TrustCaps {
                        can_discover: true,
                        can_sync_from: true,
                    },
                },
            ),
            trust_event(
                pair_id.clone(),
                TrustEvent::SpaceTrustGranted {
                    granter_node_id: granter.into(),
                    grantee_node_id: grantee.into(),
                    space_id: space_y.into(),
                    capabilities: TrustCaps {
                        can_discover: true,
                        can_sync_from: false,
                    },
                },
            ),
        ],
    )
    .await?;

    assert_eq!(store.rebuild_trust_state_cache().await?, 1);

    // Verify per-space capabilities
    let caps_x = store
        .trust_caps_for_space(granter, grantee, space_x)
        .await?
        .expect("should have caps for space_x");
    assert!(caps_x.can_discover);
    assert!(caps_x.can_sync_from);

    let caps_y = store
        .trust_caps_for_space(granter, grantee, space_y)
        .await?
        .expect("should have caps for space_y");
    assert!(caps_y.can_discover);
    assert!(!caps_y.can_sync_from);

    // Verify is_discoverable_by
    assert!(store.is_discoverable_by(granter, grantee, space_x).await?);
    assert!(store.is_discoverable_by(granter, grantee, space_y).await?);
    assert!(
        !store
            .is_discoverable_by(granter, grantee, "space_z")
            .await?
    );

    // Verify list_trust_grants_from
    let grants_from_alice = store.list_trust_grants_from(granter).await?;
    assert_eq!(grants_from_alice.len(), 1);
    assert_eq!(grants_from_alice[0].0, grantee);
    assert_eq!(grants_from_alice[0].1.grants.len(), 2);

    // Revoke space_x trust
    append_domain_events(
        &store,
        &[trust_event(
            pair_id.clone(),
            TrustEvent::SpaceTrustRevoked {
                granter_node_id: granter.into(),
                grantee_node_id: grantee.into(),
                space_id: space_x.into(),
            },
        )],
    )
    .await?;

    assert_eq!(store.rebuild_trust_state_cache().await?, 1);

    // space_x revoked, space_y still active
    assert!(
        store
            .trust_caps_for_space(granter, grantee, space_x)
            .await?
            .is_none()
    );
    assert!(
        store
            .trust_caps_for_space(granter, grantee, space_y)
            .await?
            .is_some()
    );

    // list_trust_grants_from still returns the pair (space_y remains)
    let grants = store.list_trust_grants_from(granter).await?;
    assert_eq!(grants.len(), 1);
    assert_eq!(grants[0].1.grants.len(), 1);

    Ok(())
}

/// Spec: specs/authorization.md § "Directional Trust Model"
#[tokio::test]
async fn space_trust_directionality() -> Result<()> {
    use kinhive_backend::event_emitter::trust_event;
    use kinhive_backend::trust_reducer::{TrustCaps, TrustEvent};

    let (store, _dir) = fresh_store().await?;

    // Alice grants Carol trust on space_x
    append_domain_events(
        &store,
        &[trust_event(
            "alice:carol",
            TrustEvent::SpaceTrustGranted {
                granter_node_id: "alice".into(),
                grantee_node_id: "carol".into(),
                space_id: "space_x".into(),
                capabilities: TrustCaps {
                    can_discover: true,
                    can_sync_from: true,
                },
            },
        )],
    )
    .await?;

    store.rebuild_trust_state_cache().await?;

    // Carol can discover Alice on space_x
    assert!(
        store
            .is_discoverable_by("alice", "carol", "space_x")
            .await?
    );
    // But Alice cannot discover Carol (no reverse grant)
    assert!(
        !store
            .is_discoverable_by("carol", "alice", "space_x")
            .await?
    );

    Ok(())
}

/// Spec: specs/authorization.md § "Periodic Authorization Enforcement" [AUTH-013]
#[tokio::test]
async fn next_entitlement_expiry_skips_spent_claimed_deadlines() -> Result<()> {
    let (store, _dir) = fresh_store().await?;
    let ticket_id = "ticket-wake-spent";
    append_domain_events(
        &store,
        &[
            ticket_event(
                ticket_id,
                TicketEvent::Issued {
                    ticket_id: ticket_id.to_string(),
                    share_id: "share-wake".to_string(),
                    mode: "Read".to_string(),
                    ticket: "ticket-string-wake-spent".to_string(),
                    created_at: "2026-01-01T00:00:00Z".to_string(),
                    expires_at: Some("2026-01-01T00:00:05Z".to_string()),
                    constraints: vec![TicketConstraint::MaxUses { max: 1 }],
                    cedar_policy: None,
                    entitlement_count: 1,
                    max_uses_per_entitlement: 1,
                    link_expires_at: None,
                },
            ),
            ticket_event(
                ticket_id,
                TicketEvent::EntitlementCreated {
                    entitlement_id: "ent-wake-spent".to_string(),
                    max_uses: 1,
                    link_expires_at: None,
                },
            ),
            ticket_event(
                ticket_id,
                TicketEvent::EntitlementClaimed {
                    entitlement_id: "ent-wake-spent".to_string(),
                    claimer_node_id: "peer-wake".to_string(),
                },
            ),
        ],
    )
    .await?;

    let next = store.next_entitlement_expiry().await?;
    assert!(
        next.is_none(),
        "a spent redemption deadline on a claimed entitlement must not drive the wake \
         schedule (it busy-spins the enforcement loop), got {next:?}"
    );
    Ok(())
}

/// Spec: specs/authorization.md § "Periodic Authorization Enforcement" [AUTH-013]
#[tokio::test]
async fn next_entitlement_expiry_tracks_pending_deadline() -> Result<()> {
    let (store, _dir) = fresh_store().await?;
    let ticket_id = "ticket-wake-future";
    append_domain_events(
        &store,
        &[
            ticket_event(
                ticket_id,
                TicketEvent::Issued {
                    ticket_id: ticket_id.to_string(),
                    share_id: "share-wake".to_string(),
                    mode: "Read".to_string(),
                    ticket: "ticket-string-wake-future".to_string(),
                    created_at: "2026-01-01T00:00:00Z".to_string(),
                    expires_at: Some("2099-01-01T00:00:00Z".to_string()),
                    constraints: vec![TicketConstraint::MaxUses { max: 1 }],
                    cedar_policy: None,
                    entitlement_count: 1,
                    max_uses_per_entitlement: 1,
                    link_expires_at: None,
                },
            ),
            ticket_event(
                ticket_id,
                TicketEvent::EntitlementCreated {
                    entitlement_id: "ent-wake-future".to_string(),
                    max_uses: 1,
                    link_expires_at: None,
                },
            ),
        ],
    )
    .await?;

    let next = store
        .next_entitlement_expiry()
        .await?
        .expect("a future redemption deadline must be scheduled");
    let expected =
        chrono::DateTime::parse_from_rfc3339("2099-01-01T00:00:00Z")?.with_timezone(&chrono::Utc);
    assert_eq!(next, expected);
    Ok(())
}

/// Spec: specs/ticket-lifecycle.md § "Ticket Constraint Updates" [TLC-002]
#[tokio::test]
async fn legacy_constraints_updated_event_replays_as_max_uses_only() -> Result<()> {
    let (store, _dir) = fresh_store().await?;
    let ticket_id = "ticket-legacy-constraint-update";

    let events = vec![
        ticket_event(
            ticket_id,
            TicketEvent::Issued {
                ticket_id: ticket_id.to_string(),
                share_id: "share-1".to_string(),
                mode: "Read".to_string(),
                ticket: format!("ticket-string-{ticket_id}"),
                created_at: "2026-01-01T00:00:00Z".to_string(),
                expires_at: None,
                constraints: vec![
                    TicketConstraint::MaxUses { max: 3 },
                    TicketConstraint::ExpiresAfter { duration_secs: 600 },
                ],
                cedar_policy: None,
                entitlement_count: 1,
                max_uses_per_entitlement: 3,
                link_expires_at: None,
            },
        ),
        ticket_event(
            ticket_id,
            TicketEvent::EntitlementCreated {
                entitlement_id: "ent-legacy-1".to_string(),
                max_uses: 3,
                link_expires_at: None,
            },
        ),
    ];
    append_domain_events(&store, &events).await?;

    // Payload exactly as a pre-Story-105 event log wrote it.
    store
        .append_events(&[EventRecord {
            stream_id: format!("ticket:{ticket_id}"),
            event_type: "ConstraintsUpdated".to_string(),
            payload: r#"{"ConstraintsUpdated":{"new_max_uses":1}}"#.to_string(),
            metadata: None,
        }])
        .await?;

    let issued = store
        .get_projected_issued_ticket(ticket_id)
        .await?
        .expect("projected issued ticket");
    assert_eq!(
        issued.constraints,
        vec![
            TicketConstraint::MaxUses { max: 1 },
            TicketConstraint::ExpiresAfter { duration_secs: 600 },
        ],
        "a legacy max-uses-only update must project exactly as before"
    );
    Ok(())
}
