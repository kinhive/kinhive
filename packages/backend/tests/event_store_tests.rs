//! Integration tests for the event store and domain reducer infrastructure.
//!
//! Spec: spdd/analysis/GGQPA-XXX-202605041200-[Analysis]-event-sourcing-state-machine-reducers.md

use tempfile::tempdir;

use kinhive_backend::event_store::{EventRecord, Snapshot};
use kinhive_backend::reducer::{DomainReducer, ReducerResult, reduce_batch};
use kinhive_backend::ticket_store::SqliteTicketStore;

// ── Helper ────────────────────────────────────────────────────────────────────

async fn fresh_store() -> (SqliteTicketStore, tempfile::TempDir) {
    let dir = tempdir().expect("temp dir");
    let store = SqliteTicketStore::load(dir.path().join("tickets.sqlite3"))
        .await
        .expect("store init");
    (store, dir)
}

// ── EventStore: append + load ─────────────────────────────────────────────────

#[tokio::test]
async fn append_events_assigns_sequential_sequences() {
    let (store, _dir) = fresh_store().await;

    let events = vec![
        EventRecord {
            stream_id: "ticket:t1".into(),
            event_type: "TicketIssued".into(),
            payload: r#"{"share_id":"s1"}"#.into(),
            metadata: None,
        },
        EventRecord {
            stream_id: "ticket:t1".into(),
            event_type: "EntitlementCreated".into(),
            payload: r#"{"entitlement_id":"e1"}"#.into(),
            metadata: Some(r#"{"actor":"owner"}"#.into()),
        },
    ];

    let stored = store.append_events(&events).await.unwrap();

    assert_eq!(stored.len(), 2);
    assert_eq!(stored[0].sequence, 1);
    assert_eq!(stored[1].sequence, 2);
    assert_eq!(stored[0].stream_id, "ticket:t1");
    assert_eq!(stored[0].event_type, "TicketIssued");
    assert_eq!(stored[1].metadata, Some(r#"{"actor":"owner"}"#.into()));
}

#[tokio::test]
async fn separate_streams_have_independent_sequences() {
    let (store, _dir) = fresh_store().await;

    let events = vec![
        EventRecord {
            stream_id: "ticket:t1".into(),
            event_type: "A".into(),
            payload: "{}".into(),
            metadata: None,
        },
        EventRecord {
            stream_id: "ticket:t2".into(),
            event_type: "B".into(),
            payload: "{}".into(),
            metadata: None,
        },
        EventRecord {
            stream_id: "ticket:t1".into(),
            event_type: "C".into(),
            payload: "{}".into(),
            metadata: None,
        },
    ];

    let stored = store.append_events(&events).await.unwrap();

    // t1 events get sequences 1, 2
    assert_eq!(stored[0].sequence, 1); // t1, first
    assert_eq!(stored[2].sequence, 2); // t1, second
    // t2 event gets sequence 1
    assert_eq!(stored[1].sequence, 1); // t2, first
}

#[tokio::test]
async fn load_stream_returns_events_in_order() {
    let (store, _dir) = fresh_store().await;

    let events = vec![
        EventRecord {
            stream_id: "peer:p1".into(),
            event_type: "Joined".into(),
            payload: r#"{"share":"s1"}"#.into(),
            metadata: None,
        },
        EventRecord {
            stream_id: "peer:p1".into(),
            event_type: "GrantCreated".into(),
            payload: r#"{"cap":"read"}"#.into(),
            metadata: None,
        },
    ];
    store.append_events(&events).await.unwrap();

    let loaded = store.load_stream("peer:p1", None).await.unwrap();
    assert_eq!(loaded.len(), 2);
    assert_eq!(loaded[0].event_type, "Joined");
    assert_eq!(loaded[1].event_type, "GrantCreated");
    assert_eq!(loaded[0].sequence, 1);
    assert_eq!(loaded[1].sequence, 2);
}

#[tokio::test]
async fn load_stream_after_sequence_filters_old_events() {
    let (store, _dir) = fresh_store().await;

    let events: Vec<EventRecord> = (1..=5)
        .map(|i| EventRecord {
            stream_id: "s1".into(),
            event_type: format!("E{i}"),
            payload: "{}".into(),
            metadata: None,
        })
        .collect();
    store.append_events(&events).await.unwrap();

    let loaded = store.load_stream("s1", Some(3)).await.unwrap();
    assert_eq!(loaded.len(), 2);
    assert_eq!(loaded[0].event_type, "E4");
    assert_eq!(loaded[1].event_type, "E5");
}

#[tokio::test]
async fn load_stream_returns_empty_for_unknown_stream() {
    let (store, _dir) = fresh_store().await;

    let loaded = store.load_stream("nonexistent", None).await.unwrap();
    assert!(loaded.is_empty());
}

#[tokio::test]
async fn append_empty_batch_returns_empty_vec() {
    let (store, _dir) = fresh_store().await;

    let stored = store.append_events(&[]).await.unwrap();
    assert!(stored.is_empty());
}

// ── Snapshots ─────────────────────────────────────────────────────────────────

#[tokio::test]
async fn save_and_load_snapshot() {
    let (store, _dir) = fresh_store().await;

    let snap = Snapshot {
        stream_id: "ticket:t1".into(),
        state: r#"{"status":"Pending"}"#.into(),
        last_sequence: 5,
        created_at: String::new(), // DB default
    };

    store.save_snapshot(&snap).await.unwrap();

    let loaded = store.load_snapshot("ticket:t1").await.unwrap().unwrap();
    assert_eq!(loaded.stream_id, "ticket:t1");
    assert_eq!(loaded.state, r#"{"status":"Pending"}"#);
    assert_eq!(loaded.last_sequence, 5);
    assert!(!loaded.created_at.is_empty());
}

#[tokio::test]
async fn save_snapshot_upserts() {
    let (store, _dir) = fresh_store().await;

    let snap1 = Snapshot {
        stream_id: "s1".into(),
        state: r#"{"v":1}"#.into(),
        last_sequence: 3,
        created_at: String::new(),
    };
    store.save_snapshot(&snap1).await.unwrap();

    let snap2 = Snapshot {
        stream_id: "s1".into(),
        state: r#"{"v":2}"#.into(),
        last_sequence: 7,
        created_at: String::new(),
    };
    store.save_snapshot(&snap2).await.unwrap();

    let loaded = store.load_snapshot("s1").await.unwrap().unwrap();
    assert_eq!(loaded.state, r#"{"v":2}"#);
    assert_eq!(loaded.last_sequence, 7);
}

#[tokio::test]
async fn load_snapshot_returns_none_for_unknown() {
    let (store, _dir) = fresh_store().await;

    let loaded = store.load_snapshot("no-such").await.unwrap();
    assert!(loaded.is_none());
}

// ── DomainReducer trait ───────────────────────────────────────────────────────

// A minimal test reducer to verify the trait and reduce_batch work correctly.

#[derive(Debug, Clone, PartialEq)]
enum CounterState {
    Zero,
    Positive(u64),
}

#[derive(Debug)]
enum CounterEvent {
    Increment(u64),
    Reset,
}

#[derive(Debug, PartialEq)]
enum CounterEffect {
    Notify(u64),
}

#[derive(Debug)]
struct CounterError;

impl std::fmt::Display for CounterError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "cannot decrement below zero")
    }
}

impl std::error::Error for CounterError {}

struct CounterReducer;

impl DomainReducer for CounterReducer {
    type State = CounterState;
    type Event = CounterEvent;
    type Effect = CounterEffect;
    type Error = CounterError;

    fn reduce(
        state: &CounterState,
        event: &CounterEvent,
    ) -> ReducerResult<CounterState, CounterEffect, CounterError> {
        match (state, event) {
            (CounterState::Zero, CounterEvent::Increment(n)) => {
                Ok((CounterState::Positive(*n), vec![CounterEffect::Notify(*n)]))
            }
            (CounterState::Positive(cur), CounterEvent::Increment(n)) => {
                let new = cur + n;
                Ok((
                    CounterState::Positive(new),
                    vec![CounterEffect::Notify(new)],
                ))
            }
            (_, CounterEvent::Reset) => Ok((CounterState::Zero, vec![])),
        }
    }
}

#[test]
fn reducer_single_event() {
    let (state, effects) =
        CounterReducer::reduce(&CounterState::Zero, &CounterEvent::Increment(5)).unwrap();
    assert_eq!(state, CounterState::Positive(5));
    assert_eq!(effects, vec![CounterEffect::Notify(5)]);
}

#[test]
fn reducer_reset_clears_state() {
    let (state, effects) =
        CounterReducer::reduce(&CounterState::Positive(10), &CounterEvent::Reset).unwrap();
    assert_eq!(state, CounterState::Zero);
    assert!(effects.is_empty());
}

#[test]
fn reduce_batch_folds_events() {
    let events = vec![
        CounterEvent::Increment(3),
        CounterEvent::Increment(7),
        CounterEvent::Reset,
        CounterEvent::Increment(1),
    ];

    let (state, effects) = reduce_batch::<CounterReducer>(&CounterState::Zero, &events).unwrap();

    assert_eq!(state, CounterState::Positive(1));
    assert_eq!(
        effects,
        vec![
            CounterEffect::Notify(3),
            CounterEffect::Notify(10),
            CounterEffect::Notify(1),
        ]
    );
}

#[test]
fn reduce_batch_empty_events_returns_initial_state() {
    let (state, effects) =
        reduce_batch::<CounterReducer>(&CounterState::Positive(42), &[]).unwrap();
    assert_eq!(state, CounterState::Positive(42));
    assert!(effects.is_empty());
}
