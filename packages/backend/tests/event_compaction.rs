//! Integration tests for event-stream compaction (Story 23).

use kinhive_backend::event_store::{
    EventRecord, NON_TERMINAL_COMPACTION_MIN_EVENTS, Snapshot, StoredEvent,
};
use kinhive_backend::events::DomainEvent;
use kinhive_backend::reducer::DomainReducer;
use kinhive_backend::ticket_policy::TicketConstraint;
use kinhive_backend::ticket_reducer::{TicketEvent, TicketReducer, TicketState};
use kinhive_backend::ticket_store::SqliteTicketStore;

const ACTIVE_STREAM: &str = "ticket:ticket-fold";
const ACTIVE_TICKET: &str = "ticket-fold";

fn ticket_record(ticket_id: &str, event: TicketEvent) -> EventRecord {
    let domain_event = DomainEvent::Ticket {
        ticket_id: ticket_id.to_string(),
        event,
    };
    EventRecord {
        stream_id: domain_event.stream_id(),
        event_type: domain_event.event_type().to_string(),
        payload: domain_event.payload_json(),
        metadata: None,
    }
}

fn issued_event() -> TicketEvent {
    TicketEvent::Issued {
        ticket_id: ACTIVE_TICKET.to_string(),
        share_id: "share-1".to_string(),
        mode: "Read".to_string(),
        ticket: "active-ticket".to_string(),
        created_at: "2026-01-01T00:00:00Z".to_string(),
        expires_at: None,
        constraints: vec![TicketConstraint::MaxUses { max: 5 }],
        cedar_policy: None,
        entitlement_count: 1,
        max_uses_per_entitlement: 5,
        link_expires_at: None,
    }
}

fn entitlement_created(index: usize) -> TicketEvent {
    TicketEvent::EntitlementCreated {
        entitlement_id: format!("entitlement-{index}"),
        max_uses: 5,
        link_expires_at: None,
    }
}

fn consumer_bound(index: usize) -> TicketEvent {
    TicketEvent::ConsumerBound {
        consumer_peer_id: format!("peer-{index}"),
    }
}

/// Append an active ticket stream of `total_events` events: one `Issued` followed
/// by `EntitlementCreated` events, leaving the ticket in `Pending`.
async fn append_active_ticket_stream(
    store: &SqliteTicketStore,
    ticket_id: &str,
    total_events: usize,
) -> anyhow::Result<()> {
    let mut records = vec![ticket_record(ticket_id, issued_event())];
    for index in 1..total_events {
        records.push(ticket_record(ticket_id, entitlement_created(index)));
    }
    store.append_events(&records).await?;
    Ok(())
}

fn decode_events(events: &[StoredEvent]) -> Vec<TicketEvent> {
    events
        .iter()
        .map(|stored| serde_json::from_str(&stored.payload).expect("ticket event payload"))
        .collect()
}

fn bootstrap_state(events: &[TicketEvent]) -> TicketState {
    match events.first() {
        Some(TicketEvent::Issued {
            entitlement_count,
            max_uses_per_entitlement,
            ..
        }) => TicketState::Pending {
            use_count: 0,
            max_uses: *max_uses_per_entitlement,
            entitlement_count: *entitlement_count,
        },
        other => panic!("ticket stream must start with Issued, got {other:?}"),
    }
}

fn fold(initial: &TicketState, events: &[TicketEvent]) -> TicketState {
    let mut state = initial.clone();
    for event in events {
        let (next, _) = TicketReducer::reduce(&state, event).expect("reducer accepts event");
        state = next;
    }
    state
}

async fn append_n(store: &SqliteTicketStore, stream_id: &str, n: usize) -> anyhow::Result<()> {
    let events: Vec<EventRecord> = (0..n)
        .map(|i| EventRecord {
            stream_id: stream_id.to_string(),
            event_type: "Test".to_string(),
            payload: i.to_string(),
            metadata: None,
        })
        .collect();
    store.append_events(&events).await?;
    Ok(())
}

async fn save(
    store: &SqliteTicketStore,
    stream_id: &str,
    state: &str,
    last_sequence: i64,
) -> anyhow::Result<()> {
    store
        .save_snapshot(&Snapshot {
            stream_id: stream_id.to_string(),
            state: state.to_string(),
            last_sequence,
            created_at: String::new(),
        })
        .await?;
    Ok(())
}

/// Spec: specs/authorization.md § "Event Compaction"
#[tokio::test]
async fn terminal_ticket_stream_is_compacted_non_terminal_preserved() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let store = SqliteTicketStore::load(dir.path().join("tickets.sqlite3")).await?;

    append_n(&store, "ticket:ticket-1", 5).await?;
    save(&store, "ticket:ticket-1", "\"Revoked\"", 3).await?;

    append_n(&store, "ticket:ticket-2", 5).await?;
    save(
        &store,
        "ticket:ticket-2",
        "{\"Pending\":{\"use_count\":0,\"max_uses\":1,\"entitlement_count\":0}}",
        3,
    )
    .await?;

    let stats = store.compact_terminal_streams(0).await?;
    assert_eq!(stats.streams_compacted, 1);
    assert_eq!(stats.events_deleted, 3);

    // Post-snapshot events (sequence 4, 5) are preserved.
    let remaining = store.load_stream("ticket:ticket-1", None).await?;
    assert_eq!(remaining.len(), 2);
    assert!(remaining.iter().all(|e| e.sequence > 3));

    // Non-terminal stream is untouched.
    let other = store.load_stream("ticket:ticket-2", None).await?;
    assert_eq!(other.len(), 5);

    Ok(())
}

/// Spec: specs/authorization.md § "Event Compaction"
#[tokio::test]
async fn compaction_is_idempotent() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let store = SqliteTicketStore::load(dir.path().join("tickets.sqlite3")).await?;

    append_n(&store, "peer:node-1", 3).await?;
    save(
        &store,
        "peer:node-1",
        "{\"active_grants\":0,\"whitelisted\":false}",
        3,
    )
    .await?;

    let first = store.compact_terminal_streams(0).await?;
    assert_eq!(first.events_deleted, 3);

    let second = store.compact_terminal_streams(0).await?;
    assert_eq!(second.events_deleted, 0);
    assert_eq!(second.streams_compacted, 0);

    Ok(())
}

/// Spec: specs/authorization.md § "Event Compaction"
#[tokio::test]
async fn retention_window_preserves_recent_events() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let store = SqliteTicketStore::load(dir.path().join("tickets.sqlite3")).await?;

    append_n(&store, "ticket:ticket-9", 3).await?;
    save(&store, "ticket:ticket-9", "\"Expired\"", 3).await?;

    // 1000-day retention: everything is "recent", nothing is deleted.
    let stats = store.compact_terminal_streams(1000).await?;
    assert_eq!(stats.events_deleted, 0);

    Ok(())
}

/// Spec: specs/authorization.md § "Event Compaction"
#[tokio::test]
async fn active_stream_snapshot_fold_preserves_replayed_state() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let store = SqliteTicketStore::load(dir.path().join("tickets.sqlite3")).await?;

    append_active_ticket_stream(&store, ACTIVE_TICKET, 250).await?;
    store.rebuild_ticket_state_cache().await?;

    let snapshot = store
        .load_snapshot(ACTIVE_STREAM)
        .await?
        .expect("projection threshold saves a snapshot");
    assert_eq!(snapshot.last_sequence, 250);

    let before = store
        .load_ticket_state_cache(ACTIVE_STREAM)
        .await?
        .expect("projected state");
    assert!(
        matches!(before.state, TicketState::Pending { .. }),
        "stream must be active, got {:?}",
        before.state
    );

    let stats = store.compact_active_streams(0).await?;
    assert_eq!(stats.streams_folded, 1);
    assert_eq!(stats.events_deleted, 250);
    assert!(
        store.load_stream(ACTIVE_STREAM, None).await?.is_empty(),
        "every pre-snapshot event is folded into the snapshot"
    );

    let surviving = store
        .load_snapshot(ACTIVE_STREAM)
        .await?
        .expect("the snapshot survives");
    assert_eq!(surviving.last_sequence, 250);
    assert_eq!(surviving.state, before.state_json);

    // A post-compaction append replays from the snapshot alone: the surviving
    // event is an `EntitlementCreated`, which cannot bootstrap a fresh replay.
    let next_event = entitlement_created(999);
    let stored = store
        .append_events(&[ticket_record(ACTIVE_TICKET, next_event.clone())])
        .await?;
    assert_eq!(
        stored.first().map(|event| event.sequence),
        Some(251),
        "appends continue from the surviving snapshot's sequence"
    );
    store.refresh_projection_caches_for_events(&stored).await?;

    let after = store
        .load_ticket_state_cache(ACTIVE_STREAM)
        .await?
        .expect("replayed from the snapshot");
    assert_eq!(after.state, fold(&before.state, &[next_event]));
    assert_eq!(after.last_sequence, 251);

    Ok(())
}

/// Spec: specs/authorization.md § "Event Compaction"
#[tokio::test]
async fn snapshot_fold_replay_matches_full_replay() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let store = SqliteTicketStore::load(dir.path().join("tickets.sqlite3")).await?;

    append_active_ticket_stream(&store, ACTIVE_TICKET, 241).await?;
    store.rebuild_ticket_state_cache().await?;

    // Post-snapshot events stay in the log and must survive the fold.
    let mut tail: Vec<EventRecord> = (241..245)
        .map(|index| ticket_record(ACTIVE_TICKET, entitlement_created(index)))
        .collect();
    tail.push(ticket_record(ACTIVE_TICKET, consumer_bound(1)));
    tail.push(ticket_record(ACTIVE_TICKET, consumer_bound(2)));
    let tail_events: Vec<TicketEvent> = tail
        .iter()
        .map(|record| serde_json::from_str(&record.payload).expect("ticket event payload"))
        .collect();
    store.append_events(&tail).await?;

    let all_events = decode_events(&store.load_stream(ACTIVE_STREAM, None).await?);
    let full_replay = fold(&bootstrap_state(&all_events), &all_events[1..]);

    let stats = store.compact_active_streams(0).await?;
    assert_eq!(stats.streams_folded, 1);
    assert_eq!(stats.events_deleted, 241);

    let survivors = store.load_stream(ACTIVE_STREAM, None).await?;
    assert_eq!(survivors.len(), tail.len());
    assert_eq!(
        survivors.first().map(|event| event.sequence),
        Some(242),
        "only post-snapshot events survive"
    );

    let snapshot = store
        .load_snapshot(ACTIVE_STREAM)
        .await?
        .expect("the snapshot survives");
    assert_eq!(snapshot.last_sequence, 241);
    let snapshot_state: TicketState = serde_json::from_str(&snapshot.state)?;
    assert_eq!(
        snapshot_state,
        fold(&bootstrap_state(&all_events), &all_events[1..241])
    );

    let replayed = fold(&snapshot_state, &tail_events);
    assert_eq!(replayed, full_replay);

    Ok(())
}

/// Spec: specs/authorization.md § "Event Compaction"
#[tokio::test]
async fn snapshot_fold_respects_retention_and_event_threshold() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let store = SqliteTicketStore::load(dir.path().join("tickets.sqlite3")).await?;

    let threshold = NON_TERMINAL_COMPACTION_MIN_EVENTS as usize;
    append_active_ticket_stream(&store, "ticket-small", threshold).await?;
    append_active_ticket_stream(&store, "ticket-large", threshold + 50).await?;
    store.rebuild_ticket_state_cache().await?;

    // 1000-day retention: every event is younger than the window, nothing folds.
    let recent = store.compact_active_streams(1000).await?;
    assert_eq!(recent.streams_folded, 0);
    assert_eq!(recent.events_deleted, 0);

    let stats = store.compact_active_streams(0).await?;
    assert_eq!(stats.streams_folded, 1);
    assert_eq!(stats.events_deleted, (threshold + 50) as i64);

    // At the threshold the stream is kept: folding requires MORE than 200 events.
    assert_eq!(
        store.load_stream("ticket:ticket-small", None).await?.len(),
        threshold
    );
    assert!(
        store
            .load_stream("ticket:ticket-large", None)
            .await?
            .is_empty()
    );

    Ok(())
}
