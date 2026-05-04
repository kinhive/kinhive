use anyhow::{Result, anyhow};
use rusqlite::{OptionalExtension, params};

use super::ticket_store::SqliteTicketStore;

// ── Event record types ───────────────────────────────────────────────────────

/// An event to be appended to the event log.
#[derive(Debug, Clone)]
pub struct EventRecord {
    pub stream_id: String,
    pub event_type: String,
    pub payload: String,
    pub metadata: Option<String>,
}

/// A persisted event read back from the event log.
#[derive(Debug, Clone)]
pub struct StoredEvent {
    pub id: i64,
    pub stream_id: String,
    pub event_type: String,
    pub payload: String,
    pub metadata: Option<String>,
    pub created_at: String,
    pub sequence: i64,
}

/// A snapshot of a stream's materialized state at a given sequence.
#[derive(Debug, Clone)]
pub struct Snapshot {
    pub stream_id: String,
    pub state: String,
    pub last_sequence: i64,
    pub created_at: String,
}

// ── EventStore operations (extension on SqliteTicketStore) ────────────────────

impl SqliteTicketStore {
    /// Append events to the event log in a single transaction.
    ///
    /// Each event is assigned a per-stream sequence number (max existing + 1).
    /// Returns the stored events with their assigned IDs and sequences.
    pub async fn append_events(&self, events: &[EventRecord]) -> Result<Vec<StoredEvent>> {
        if events.is_empty() {
            return Ok(Vec::new());
        }

        let conn = self.connection().await;
        let tx = conn.unchecked_transaction()?;

        let mut stored = Vec::with_capacity(events.len());

        for event in events {
            let next_seq: i64 = tx
                .query_row(
                    "SELECT COALESCE(MAX(sequence), 0) + 1 FROM events WHERE stream_id = ?1",
                    params![event.stream_id],
                    |row| row.get(0),
                )
                .map_err(|e| anyhow!("failed to compute next sequence: {e}"))?;

            tx.execute(
                "INSERT INTO events (stream_id, event_type, payload, metadata, sequence) \
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    event.stream_id,
                    event.event_type,
                    event.payload,
                    event.metadata,
                    next_seq,
                ],
            )
            .map_err(|e| anyhow!("failed to insert event: {e}"))?;

            let id = tx.last_insert_rowid();

            let created_at: String = tx
                .query_row(
                    "SELECT created_at FROM events WHERE id = ?1",
                    params![id],
                    |row| row.get(0),
                )
                .map_err(|e| anyhow!("failed to read created_at: {e}"))?;

            stored.push(StoredEvent {
                id,
                stream_id: event.stream_id.clone(),
                event_type: event.event_type.clone(),
                payload: event.payload.clone(),
                metadata: event.metadata.clone(),
                created_at,
                sequence: next_seq,
            });
        }

        tx.commit()?;
        Ok(stored)
    }

    /// Load all events for a stream, optionally after a given sequence number.
    pub async fn load_stream(
        &self,
        stream_id: &str,
        after_sequence: Option<i64>,
    ) -> Result<Vec<StoredEvent>> {
        let conn = self.connection().await;
        let after = after_sequence.unwrap_or(0);

        let mut stmt = conn.prepare(
            "SELECT id, stream_id, event_type, payload, metadata, created_at, sequence \
             FROM events \
             WHERE stream_id = ?1 AND sequence > ?2 \
             ORDER BY sequence ASC",
        )?;

        let rows = stmt.query_map(params![stream_id, after], |row| {
            Ok(StoredEvent {
                id: row.get(0)?,
                stream_id: row.get(1)?,
                event_type: row.get(2)?,
                payload: row.get(3)?,
                metadata: row.get(4)?,
                created_at: row.get(5)?,
                sequence: row.get(6)?,
            })
        })?;

        let mut events = Vec::new();
        for row in rows {
            events.push(row?);
        }

        Ok(events)
    }

    /// Save (upsert) a snapshot for a stream.
    pub async fn save_snapshot(&self, snapshot: &Snapshot) -> Result<()> {
        let conn = self.connection().await;
        conn.execute(
            "INSERT INTO snapshots (stream_id, state, last_sequence) \
             VALUES (?1, ?2, ?3) \
             ON CONFLICT(stream_id) DO UPDATE SET \
               state = excluded.state, \
               last_sequence = excluded.last_sequence, \
               created_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')",
            params![snapshot.stream_id, snapshot.state, snapshot.last_sequence],
        )?;
        Ok(())
    }

    /// Load the latest snapshot for a stream, if one exists.
    pub async fn load_snapshot(&self, stream_id: &str) -> Result<Option<Snapshot>> {
        let conn = self.connection().await;
        let result = conn
            .query_row(
                "SELECT stream_id, state, last_sequence, created_at \
                 FROM snapshots WHERE stream_id = ?1",
                params![stream_id],
                |row| {
                    Ok(Snapshot {
                        stream_id: row.get(0)?,
                        state: row.get(1)?,
                        last_sequence: row.get(2)?,
                        created_at: row.get(3)?,
                    })
                },
            )
            .optional()?;

        Ok(result)
    }
}
