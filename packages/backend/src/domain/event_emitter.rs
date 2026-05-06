use anyhow::Result;
use tracing::warn;

use crate::domain::events::DomainEvent;
use crate::store::event_store::EventRecord;
use crate::store::ticket_store::SqliteTicketStore;

/// Emit domain events to the event store.
///
/// This is the dual-write bridge: existing code continues to mutate tables
/// directly, and also calls `emit()` to append to the event log.
///
/// Errors from event emission are logged but not propagated — the event
/// log is an audit/replay facility, not a critical write path (yet).
pub async fn emit(store: &SqliteTicketStore, events: &[DomainEvent]) {
    if events.is_empty() {
        return;
    }

    let records: Vec<EventRecord> = events
        .iter()
        .map(|e| EventRecord {
            stream_id: e.stream_id(),
            event_type: e.event_type().to_string(),
            payload: e.payload_json(),
            metadata: None,
        })
        .collect();

    match store.append_events(&records).await {
        Ok(stored) => {
            if let Err(err) = store.refresh_projection_caches_for_events(&stored).await {
                warn!("failed to refresh projection caches after emit: {err}");
            }
        }
        Err(err) => {
            warn!("failed to emit domain events: {err}");
        }
    }
}

/// Emit a single domain event.
pub async fn emit_one(store: &SqliteTicketStore, event: DomainEvent) {
    emit(store, std::slice::from_ref(&event)).await;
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

/// Load all events for a stream and return them (convenience wrapper).
pub async fn load_stream(
    store: &SqliteTicketStore,
    stream_id: &str,
) -> Result<Vec<crate::store::event_store::StoredEvent>> {
    store.load_stream(stream_id, None).await
}
