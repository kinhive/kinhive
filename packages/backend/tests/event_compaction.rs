//! Integration tests for event-stream compaction (Story 23, Phase 1).

use kinhive_backend::event_store::{EventRecord, Snapshot};
use kinhive_backend::ticket_store::SqliteTicketStore;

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
