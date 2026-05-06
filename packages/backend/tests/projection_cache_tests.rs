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
use backend_rs::ticket_policy::{TicketConstraint, TicketStatus};
use backend_rs::ticket_reducer::{TicketEvent, TicketState};
use backend_rs::ticket_store::{SqliteTicketStore, StoredIssuedTicket};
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

fn sample_issued(ticket_id: &str, max_uses: u64) -> StoredIssuedTicket {
    StoredIssuedTicket {
        id: ticket_id.to_string(),
        share_id: "share-1".to_string(),
        mode: "Read".to_string(),
        ticket: format!("ticket-string-{ticket_id}"),
        status: TicketStatus::Pending,
        created_at: chrono::Utc::now().to_rfc3339(),
        expires_at: None,
        use_count: 0,
        constraints: vec![TicketConstraint::MaxUses { max: max_uses }],
        cedar_policy: None,
    }
}

fn make_peer_id(seed: u8) -> iroh::EndpointId {
    SecretKey::from_bytes(&[seed; 32]).public()
}

/// Spec: specs/ticket-lifecycle.md § "Ticket State Machine"
#[tokio::test]
async fn ticket_state_cache_matches_issued_tickets_after_rebuild() -> Result<()> {
    let (store, _dir) = fresh_store().await?;
    let ticket_id = "ticket-projection-1";

    store.insert_issued(&sample_issued(ticket_id, 2)).await?;
    store.increment_use_count(ticket_id).await?;
    store.increment_use_count(ticket_id).await?;
    store
        .update_status(ticket_id, &TicketStatus::Claimed)
        .await?;

    let events = vec![
        ticket_event(
            ticket_id,
            TicketEvent::Issued {
                ticket_id: ticket_id.to_string(),
                share_id: "share-1".to_string(),
                mode: "Read".to_string(),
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
        .get_issued_by_id(ticket_id)
        .await?
        .expect("issued ticket row");
    assert_eq!(issued.status, TicketStatus::Claimed);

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
