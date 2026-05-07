//! Integration tests for the Phase B projection cache layer.

use std::path::Path;

use anyhow::Result;
use backend_rs::auth::AuthHook;
use backend_rs::create_app_with_state;
use backend_rs::event_emitter::{emit, peer_event, ticket_event};
use backend_rs::event_store::EventRecord;
use backend_rs::event_store::Snapshot;
use backend_rs::events::DomainEvent;
use backend_rs::peer_grant_store::GrantCapability;
use backend_rs::peer_reducer::{PeerAccessState, PeerEvent};
use backend_rs::ticket_policy::{TicketConstraint, TicketStatus, default_constraints};
use backend_rs::ticket_reducer::{TicketEvent, TicketState};
use backend_rs::ticket_store::SqliteTicketStore;
use iroh::SecretKey;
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
async fn ticket_state_cache_matches_issued_tickets_after_rebuild() -> Result<()> {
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
            },
        ),
        ticket_event(
            ticket_id,
            TicketEvent::EntitlementCreated {
                entitlement_id: "ent-1".to_string(),
                max_uses: 2,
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

    emit(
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
                },
            ),
            ticket_event(
                ticket_id,
                TicketEvent::EntitlementCreated {
                    entitlement_id: "ent-live".to_string(),
                    max_uses: 1,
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
    .await;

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

    emit(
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
                },
            ),
            ticket_event(
                ticket_id,
                TicketEvent::EntitlementCreated {
                    entitlement_id: "ent-projected".to_string(),
                    max_uses: 3,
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
    .await;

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

/// Spec: specs/ticket-lifecycle.md § "Ticket Issuance"
#[tokio::test]
async fn projected_issued_ticket_preserves_backward_compatibility_for_old_payloads() -> Result<()> {
    let (store, _dir) = fresh_store().await?;
    let ticket_id = "ticket-projection-old";

    store
        .append_events(&[EventRecord {
            stream_id: format!("ticket:{ticket_id}"),
            event_type: "TicketIssued".to_string(),
            payload: serde_json::json!({
                "Issued": {
                    "ticket_id": ticket_id,
                    "share_id": "share-legacy",
                    "mode": "Read",
                    "entitlement_count": 1,
                    "max_uses_per_entitlement": 1
                }
            })
            .to_string(),
            metadata: None,
        }])
        .await?;

    assert_eq!(store.rebuild_ticket_state_cache().await?, 1);

    let projected = store
        .get_projected_issued_ticket(ticket_id)
        .await?
        .expect("projected legacy issued ticket");
    assert_eq!(projected.id, ticket_id);
    assert_eq!(projected.share_id, "share-legacy");
    assert_eq!(projected.mode, "Read");
    assert_eq!(projected.ticket, "");
    assert_eq!(projected.status, TicketStatus::Pending);
    assert_eq!(projected.created_at, "");
    assert_eq!(projected.expires_at, None);
    assert_eq!(projected.use_count, 0);
    assert_eq!(projected.constraints, default_constraints());
    assert_eq!(projected.cedar_policy, None);

    Ok(())
}

/// Spec: specs/authorization.md § "Entitlement Claim Flow"
#[tokio::test]
async fn projected_entitlements_materialize_claims_revokes_and_consumer_counts() -> Result<()> {
    let (store, _dir) = fresh_store().await?;
    let ticket_id = "ticket-entitlements-1";

    emit(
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
                },
            ),
            ticket_event(
                ticket_id,
                TicketEvent::EntitlementCreated {
                    entitlement_id: "ent-1".to_string(),
                    max_uses: 1,
                },
            ),
            ticket_event(
                ticket_id,
                TicketEvent::EntitlementCreated {
                    entitlement_id: "ent-2".to_string(),
                    max_uses: 2,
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
    .await;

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

/// Spec: specs/authorization.md § "Whitelist Enforcement"
#[tokio::test]
async fn projected_peer_grants_filter_active_grants_across_queries() -> Result<()> {
    let (store, _dir) = fresh_store().await?;

    emit(
        &store,
        &[
            peer_event(
                "peer-a",
                PeerEvent::GrantCreated {
                    node_id: "peer-a".to_string(),
                    share_id: "share-1".to_string(),
                    capability: "Read".to_string(),
                    entitlement_id: Some("ent-1".to_string()),
                },
            ),
            peer_event(
                "peer-a",
                PeerEvent::GrantCreated {
                    node_id: "peer-a".to_string(),
                    share_id: "share-2".to_string(),
                    capability: "Write".to_string(),
                    entitlement_id: Some("ent-2".to_string()),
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
                },
            ),
        ],
    )
    .await;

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

/// Spec: specs/authorization.md § "Whitelist Enforcement"
#[tokio::test]
async fn peer_state_cache_matches_legacy_grants_and_auth_after_rebuild() -> Result<()> {
    let dir = tempdir()?;
    let (_router, handles, state) =
        create_app_with_state(dir.path().to_path_buf(), AuthHook::new()).await?;

    let peer_id = make_peer_id(11);
    let peer_id_str = peer_id.to_string();

    state
        .ticket_store
        .upsert_peer_grant(
            &peer_id_str,
            "share-1",
            GrantCapability::Read,
            Some("ent-1"),
        )
        .await?;
    state.auth.allow(peer_id);
    state.trusted_peers.remember_many([peer_id]).await?;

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
                },
            ),
            peer_event(
                peer_id_str.clone(),
                PeerEvent::Whitelisted {
                    node_id: peer_id_str.clone(),
                },
            ),
            peer_event(
                peer_id_str.clone(),
                PeerEvent::TrustAdded {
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
            trusted: true,
        }
    );
    assert_eq!(
        state
            .ticket_store
            .list_grants_for_node(&peer_id_str)
            .await?
            .len(),
        1
    );
    assert!(state.auth.is_allowed(&peer_id));

    handles.close().await;
    Ok(())
}

/// Spec: specs/authorization.md § "Whitelist Enforcement"
#[tokio::test]
async fn startup_rebuilds_auth_whitelist_from_event_log_with_empty_peer_grants() -> Result<()> {
    let dir = tempdir()?;
    seed_peer_projection_events(dir.path(), make_peer_id(12)).await?;

    let (_router, handles, state) =
        create_app_with_state(dir.path().to_path_buf(), AuthHook::new()).await?;

    let peer_id = make_peer_id(12);
    let peer_id_str = peer_id.to_string();
    assert_eq!(
        state
            .ticket_store
            .list_grants_for_node(&peer_id_str)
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
    assert!(cached.state.trusted);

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
            PeerEvent::TrustAdded {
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
    assert!(cached.state.trusted);

    Ok(())
}

async fn seed_peer_projection_events(data_dir: &Path, peer_id: iroh::EndpointId) -> Result<()> {
    let store = SqliteTicketStore::load(data_dir.join("tickets.sqlite3")).await?;
    let peer_id_str = peer_id.to_string();
    append_domain_events(
        &store,
        &[
            peer_event(
                peer_id_str.clone(),
                PeerEvent::Whitelisted {
                    node_id: peer_id_str.clone(),
                },
            ),
            peer_event(
                peer_id_str.clone(),
                PeerEvent::TrustAdded {
                    node_id: peer_id_str.clone(),
                },
            ),
        ],
    )
    .await?;
    Ok(())
}
