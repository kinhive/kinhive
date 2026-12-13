//! Projection rebuild equivalence: a full rebuild from the event log must
//! reproduce exactly the state the incremental path materialized.
//!
//! Every read of a ticket, peer grant or trust grant answers from a projection
//! cache row, so a rebuild that disagrees with incremental state corrupts reads
//! silently — a wrong row is indistinguishable from a right one until something
//! downstream breaks. These tests pin the two paths together for all three
//! projections.
//!
//! The rebuild is driven against a cache that is deliberately STALE (events were
//! appended without a projection refresh), so a rebuild that silently skipped a
//! stream would leave the stale row in place and fail the comparison rather than
//! pass vacuously.

use kinhive_backend::event_store::EventRecord;
use kinhive_backend::events::DomainEvent;
use kinhive_backend::peer_reducer::PeerEvent;
use kinhive_backend::ticket_policy::TicketConstraint;
use kinhive_backend::ticket_reducer::TicketEvent;
use kinhive_backend::ticket_store::SqliteTicketStore;
use kinhive_backend::trust_reducer::{TrustCaps, TrustEvent};

const TICKET_ID: &str = "ticket-rebuild";
const PEER_ID: &str = "peer-rebuild";
const TRUST_PAIR: &str = "granter-rebuild:grantee-rebuild";

fn record(domain_event: DomainEvent) -> EventRecord {
    EventRecord {
        stream_id: domain_event.stream_id(),
        event_type: domain_event.event_type().to_string(),
        payload: domain_event.payload_json(),
        metadata: None,
    }
}

fn ticket(event: TicketEvent) -> EventRecord {
    record(DomainEvent::Ticket {
        ticket_id: TICKET_ID.to_string(),
        event,
    })
}

fn peer(event: PeerEvent) -> EventRecord {
    record(DomainEvent::Peer {
        node_id: PEER_ID.to_string(),
        event,
    })
}

fn trust(event: TrustEvent) -> EventRecord {
    record(DomainEvent::Trust {
        trust_pair_id: TRUST_PAIR.to_string(),
        event,
    })
}

fn issued(entitlement_count: u64) -> EventRecord {
    ticket(TicketEvent::Issued {
        ticket_id: TICKET_ID.to_string(),
        share_id: "share-rebuild".to_string(),
        mode: "Read".to_string(),
        ticket: "ticket-string".to_string(),
        created_at: "2026-01-01T00:00:00Z".to_string(),
        expires_at: Some("2026-02-01T00:00:00Z".to_string()),
        link_expires_at: None,
        constraints: vec![TicketConstraint::MaxUses { max: 3 }],
        cedar_policy: None,
        entitlement_count,
        max_uses_per_entitlement: 3,
    })
}

fn entitlement(index: usize) -> EventRecord {
    ticket(TicketEvent::EntitlementCreated {
        entitlement_id: format!("entitlement-{index}"),
        max_uses: 3,
        link_expires_at: None,
    })
}

/// The first half of every stream: enough to materialize a non-trivial state.
fn head_events() -> Vec<EventRecord> {
    vec![
        issued(2),
        entitlement(0),
        entitlement(1),
        peer(PeerEvent::GrantCreated {
            node_id: PEER_ID.to_string(),
            share_id: "share-rebuild".to_string(),
            capability: "Read".to_string(),
            entitlement_id: Some("entitlement-0".to_string()),
            grant_id: kinhive_backend::services::window_service::new_grant_id(),
            epoch: 0,
        }),
        trust(TrustEvent::SpaceTrustGranted {
            granter_node_id: "granter-rebuild".to_string(),
            grantee_node_id: "grantee-rebuild".to_string(),
            space_id: "space-rebuild".to_string(),
            capabilities: TrustCaps {
                can_discover: true,
                can_sync_from: false,
            },
        }),
    ]
}

/// The second half: appended after the cache was materialized, so the cache is
/// stale until a rebuild folds them in.
fn tail_events() -> Vec<EventRecord> {
    vec![
        ticket(TicketEvent::EntitlementClaimed {
            entitlement_id: "entitlement-0".to_string(),
            claimer_node_id: "peer-consumer".to_string(),
        }),
        ticket(TicketEvent::ConsumerBound {
            consumer_peer_id: "peer-consumer".to_string(),
        }),
        peer(PeerEvent::Whitelisted {
            node_id: PEER_ID.to_string(),
        }),
        trust(TrustEvent::SpaceTrustUpdated {
            granter_node_id: "granter-rebuild".to_string(),
            grantee_node_id: "grantee-rebuild".to_string(),
            space_id: "space-rebuild".to_string(),
            capabilities: TrustCaps {
                can_discover: true,
                can_sync_from: true,
            },
        }),
    ]
}

struct CacheSnapshot {
    ticket: Option<String>,
    peer: Option<String>,
    trust: Option<String>,
}

async fn snapshot(store: &SqliteTicketStore) -> anyhow::Result<CacheSnapshot> {
    let ticket = store
        .load_ticket_state_cache(&format!("ticket:{TICKET_ID}"))
        .await?;
    let peer = store
        .load_peer_state_cache(&format!("peer:{PEER_ID}"))
        .await?;
    let trust = store
        .load_trust_state_cache(&format!("trust:{TRUST_PAIR}"))
        .await?;
    Ok(CacheSnapshot {
        ticket: ticket.map(|row| row.state_json),
        peer: peer.map(|row| row.state_json),
        trust: trust.map(|row| row.state_json),
    })
}

/// Spec: specs/authorization.md § "Event Compaction"
#[tokio::test]
async fn rebuild_reproduces_incremental_state_for_every_projection() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;

    // Reference: every event, refreshed incrementally.
    let reference = SqliteTicketStore::load(dir.path().join("reference.sqlite3")).await?;
    let mut records = head_events();
    records.extend(tail_events());
    let stored = reference.append_events(&records).await?;
    reference
        .refresh_projection_caches_for_events(&stored)
        .await?;
    let expected = snapshot(&reference).await?;
    assert!(
        expected.ticket.is_some() && expected.peer.is_some() && expected.trust.is_some(),
        "the incremental path materialized all three projections"
    );

    // Rebuild target: the head of every stream is projected, the tail is appended
    // without a refresh, so every cache row lags the event log.
    let store = SqliteTicketStore::load(dir.path().join("rebuilt.sqlite3")).await?;
    let head = store.append_events(&head_events()).await?;
    store.refresh_projection_caches_for_events(&head).await?;
    let stale = snapshot(&store).await?;
    assert!(
        stale.ticket.is_some() && stale.peer.is_some() && stale.trust.is_some(),
        "the head of every stream materialized a cache row"
    );

    store.append_events(&tail_events()).await?;
    let still_stale = snapshot(&store).await?;
    assert_eq!(
        still_stale.ticket, stale.ticket,
        "an append without a refresh leaves the ticket cache stale"
    );
    assert_eq!(
        still_stale.peer, stale.peer,
        "an append without a refresh leaves the peer cache stale"
    );
    assert_eq!(
        still_stale.trust, stale.trust,
        "an append without a refresh leaves the trust cache stale"
    );

    let stats = store.rebuild_projection_caches().await?;
    assert_eq!(stats.ticket_streams, 1, "one ticket stream rebuilt");
    assert_eq!(stats.peer_streams, 1, "one peer stream rebuilt");
    assert_eq!(stats.trust_streams, 1, "one trust stream rebuilt");

    let rebuilt = snapshot(&store).await?;
    assert_eq!(
        rebuilt.ticket, expected.ticket,
        "ticket projection: rebuild equals incremental state"
    );
    assert_eq!(
        rebuilt.peer, expected.peer,
        "peer projection: rebuild equals incremental state"
    );
    assert_eq!(
        rebuilt.trust, expected.trust,
        "trust projection: rebuild equals incremental state"
    );
    assert_ne!(
        rebuilt.ticket, stale.ticket,
        "the rebuild replaced the stale ticket row rather than leaving it"
    );

    Ok(())
}

/// A rebuild must fold a surviving snapshot and the post-snapshot tail into the
/// same state a full replay produces.
///
/// Spec: specs/authorization.md § "Event Compaction"
#[tokio::test]
async fn rebuild_matches_incremental_across_a_snapshot_boundary() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;

    let mut records = vec![issued(6)];
    for index in 0..6 {
        records.push(entitlement(index));
    }

    let reference =
        SqliteTicketStore::load_with_threshold(dir.path().join("reference.sqlite3"), 2).await?;
    let stored = reference.append_events(&records).await?;
    reference
        .refresh_projection_caches_for_events(&stored)
        .await?;
    let expected = snapshot(&reference).await?;
    assert!(
        expected.ticket.is_some(),
        "the ticket projection exists on the reference store"
    );

    // The low threshold makes the rebuild resume from a mid-stream snapshot
    // instead of replaying from the first event.
    let store =
        SqliteTicketStore::load_with_threshold(dir.path().join("rebuilt.sqlite3"), 2).await?;
    store.append_events(&records).await?;
    let stats = store.rebuild_projection_caches().await?;
    assert_eq!(stats.ticket_streams, 1, "one ticket stream rebuilt");

    let rebuilt = snapshot(&store).await?;
    assert_eq!(
        rebuilt.ticket, expected.ticket,
        "ticket projection across a snapshot boundary: rebuild equals incremental state"
    );

    Ok(())
}
