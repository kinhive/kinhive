use anyhow::Result;
use tracing::warn;

use crate::domain::events::DomainEvent;
use crate::store::event_store::EventRecord;
use crate::store::ticket_store::SqliteTicketStore;

fn to_event_records(events: &[DomainEvent]) -> Vec<EventRecord> {
    events
        .iter()
        .map(|event| EventRecord {
            stream_id: event.stream_id(),
            event_type: event.event_type().to_string(),
            payload: event.payload_json(),
            metadata: None,
        })
        .collect()
}

/// Emit domain events on a best-effort basis without propagating errors.
///
/// Appends `events` to the event log and refreshes affected projection caches.
/// Any failure from [`SqliteTicketStore::append_events`] or
/// [`SqliteTicketStore::refresh_projection_caches_for_events`] is logged via
/// [`tracing::warn!`] and swallowed, so callers cannot observe persistence or
/// projection failures.
///
/// # When to use
///
/// Reserve this helper strictly for non-critical telemetry or observability
/// paths where failing the surrounding operation on a transient SQLite error
/// would be worse than dropping the event (for example, throttled sync
/// progress updates).
///
/// All domain state mutations (tickets, entitlements, peers, trust, re-share
/// edges, revocations) MUST use [`emit_strict`] or [`emit_one_strict`] so
/// persistence and projection failures propagate to callers.
pub async fn emit_best_effort(store: &SqliteTicketStore, events: &[DomainEvent]) {
    if events.is_empty() {
        return;
    }

    let records = to_event_records(events);

    match store.append_events(&records).await {
        Ok(stored) => {
            if let Err(err) = store.refresh_projection_caches_for_events(&stored).await {
                warn!("failed to refresh projection caches after best-effort emit: {err}");
            }
        }
        Err(err) => {
            warn!("failed to emit best-effort domain events: {err}");
        }
    }
}

/// Emit a single domain event on a best-effort basis without propagating errors.
///
/// Convenience wrapper around [`emit_best_effort`]. Errors are logged via
/// [`tracing::warn!`] and swallowed; domain state mutations MUST use
/// [`emit_one_strict`] instead.
pub async fn emit_one_best_effort(store: &SqliteTicketStore, event: DomainEvent) {
    emit_best_effort(store, std::slice::from_ref(&event)).await;
}

/// Emit domain events strictly, returning an error if append or projection refresh fails.
///
/// Appends all `events` atomically in a single SQLite transaction via
/// [`SqliteTicketStore::append_events`] and refreshes affected projection
/// caches via [`SqliteTicketStore::refresh_projection_caches_for_events`].
///
/// # When to use
///
/// Default helper for all domain state mutations (tickets, entitlements, peers,
/// trust, re-share edges, revocations). Reserve [`emit_best_effort`] strictly
/// for non-critical telemetry or observability paths that must not fail their
/// caller.
pub async fn emit_strict(store: &SqliteTicketStore, events: &[DomainEvent]) -> Result<()> {
    if events.is_empty() {
        return Ok(());
    }

    let records = to_event_records(events);
    let stored = store.append_events(&records).await?;
    store.refresh_projection_caches_for_events(&stored).await?;
    Ok(())
}

/// Emit a single domain event strictly, returning an error if persistence or projection refresh fails.
///
/// Convenience wrapper around [`emit_strict`]. Default helper for single-event
/// domain state mutations.
pub async fn emit_one_strict(store: &SqliteTicketStore, event: DomainEvent) -> Result<()> {
    emit_strict(store, std::slice::from_ref(&event)).await
}

/// Helper to build a ticket event.
pub fn ticket_event(
    ticket_id: impl Into<String>,
    event: crate::domain::ticket_reducer::TicketEvent,
) -> DomainEvent {
    DomainEvent::Ticket {
        ticket_id: ticket_id.into(),
        event,
    }
}

/// Helper to build a peer event.
pub fn peer_event(
    node_id: impl Into<String>,
    event: crate::domain::peer_reducer::PeerEvent,
) -> DomainEvent {
    DomainEvent::Peer {
        node_id: node_id.into(),
        event,
    }
}

/// Helper to build a sync event.
pub fn sync_event(
    share_id: impl Into<String>,
    event: crate::domain::sync_reducer::SyncEvent,
) -> DomainEvent {
    DomainEvent::Sync {
        share_id: share_id.into(),
        event,
    }
}

/// Helper to build a trust event.
///
/// `trust_pair_id` is `"{granter_node_id}:{grantee_node_id}"`.
pub fn trust_event(
    trust_pair_id: impl Into<String>,
    event: crate::domain::trust_reducer::TrustEvent,
) -> DomainEvent {
    DomainEvent::Trust {
        trust_pair_id: trust_pair_id.into(),
        event,
    }
}

/// Helper to build a re-share edge event.
pub fn edge_event(
    edge_id: impl Into<String>,
    event: crate::domain::edge_reducer::EdgeEvent,
) -> DomainEvent {
    DomainEvent::Edge {
        edge_id: edge_id.into(),
        event,
    }
}

/// Helper to build a v2 Space event.
pub fn v2_event(
    space_id: impl Into<String>,
    event: crate::domain::space_v2_reducer::V2Event,
) -> DomainEvent {
    DomainEvent::SpaceV2 {
        space_id: space_id.into(),
        event,
    }
}

/// Load all events for a stream and return them (convenience wrapper).
pub async fn load_stream(
    store: &SqliteTicketStore,
    stream_id: &str,
) -> Result<Vec<crate::store::event_store::StoredEvent>> {
    store.load_stream(stream_id, None).await
}

#[cfg(test)]
mod tests {
    use tempfile::tempdir;

    use super::*;
    use crate::domain::sync_reducer::SyncEvent;
    use crate::domain::ticket_policy::{TicketStatus, default_constraints};
    use crate::domain::ticket_reducer::TicketEvent;

    async fn fresh_store() -> (SqliteTicketStore, tempfile::TempDir) {
        let dir = tempdir().expect("temp dir");
        let store = SqliteTicketStore::load(dir.path().join("tickets.sqlite3"))
            .await
            .expect("store init");
        (store, dir)
    }

    #[tokio::test]
    async fn emit_best_effort_empty_slice_is_noop() {
        let (store, _dir) = fresh_store().await;

        emit_best_effort(&store, &[]).await;
        emit_strict(&store, &[])
            .await
            .expect("empty strict emit should succeed");

        let count: i64 = store
            .connection()
            .await
            .query_row("SELECT COUNT(*) FROM events", [], |row| row.get(0))
            .expect("count events");
        assert_eq!(count, 0);
    }

    #[tokio::test]
    async fn emit_one_best_effort_appends_sync_event() {
        let (store, _dir) = fresh_store().await;

        emit_one_best_effort(
            &store,
            sync_event(
                "share-1",
                SyncEvent::ProgressUpdated {
                    share_id: "share-1".to_string(),
                    processed_items: 3,
                    total_items: 10,
                },
            ),
        )
        .await;

        let stored = load_stream(&store, "sync:share-1")
            .await
            .expect("load sync stream");
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0].event_type, "SyncProgressUpdated");
    }

    #[tokio::test]
    async fn emit_best_effort_swallows_append_error_while_emit_strict_propagates() {
        let (store, _dir) = fresh_store().await;
        {
            let conn = store.connection().await;
            conn.execute("DROP TABLE events", [])
                .expect("drop events table");
        }

        let event = sync_event(
            "share-err",
            SyncEvent::ReadSyncStarted {
                share_id: "share-err".to_string(),
                root_path: "/tmp/share-err".to_string(),
            },
        );

        emit_best_effort(&store, std::slice::from_ref(&event)).await;
        emit_one_best_effort(&store, event.clone()).await;

        assert!(
            emit_strict(&store, std::slice::from_ref(&event))
                .await
                .is_err()
        );
        assert!(emit_one_strict(&store, event).await.is_err());
    }

    #[tokio::test]
    async fn emit_one_strict_appends_event_and_refreshes_projection_cache() {
        let (store, _dir) = fresh_store().await;
        let ticket_id = "ticket-strict-1";

        emit_one_strict(
            &store,
            ticket_event(
                ticket_id,
                TicketEvent::Issued {
                    ticket_id: ticket_id.to_string(),
                    share_id: "share-strict".to_string(),
                    mode: "Read".to_string(),
                    ticket: "iroh-ticket-strict".to_string(),
                    created_at: "2026-01-01T00:00:00Z".to_string(),
                    expires_at: None,
                    link_expires_at: None,
                    constraints: default_constraints(),
                    cedar_policy: Some("permit(principal, action, resource);".to_string()),
                    entitlement_count: 1,
                    max_uses_per_entitlement: 1,
                },
            ),
        )
        .await
        .expect("emit_one_strict should succeed");

        let stored = load_stream(&store, &format!("ticket:{ticket_id}"))
            .await
            .expect("load ticket stream");
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0].event_type, "TicketIssued");

        let projected = store
            .get_projected_issued_ticket(ticket_id)
            .await
            .expect("query projection")
            .expect("ticket should be projected");
        assert_eq!(projected.id, ticket_id);
        assert_eq!(projected.share_id, "share-strict");
        assert_eq!(projected.status, TicketStatus::Pending);
    }
}
