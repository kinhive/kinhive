use anyhow::{Result, anyhow};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use super::ticket_store::SqliteTicketStore;
use crate::domain::peer_reducer::PeerAccessState;
use crate::domain::ticket_reducer::TicketState;
use crate::domain::trust_reducer::TrustState;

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
            // The surviving snapshot bounds the sequence space too: compaction can
            // empty a stream's log, and a sequence restart below the snapshot would
            // hide the new events from snapshot-based replay.
            let next_seq: i64 = tx
                .query_row(
                    "SELECT COALESCE(MAX(sequence_bound), 0) + 1 FROM ( \
                         SELECT MAX(sequence) AS sequence_bound FROM events WHERE stream_id = ?1 \
                         UNION ALL \
                         SELECT last_sequence FROM snapshots WHERE stream_id = ?1 \
                     )",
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

// ── Expired pending invite-link retention ────────────────────────────────────

/// Aggregate result of one invite-link prune pass.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct InvitePruneStats {
    /// Number of expired pending tickets whose history was removed.
    pub tickets_pruned: usize,
    /// Total number of event rows deleted across those tickets.
    pub events_deleted: i64,
}

impl SqliteTicketStore {
    /// Delete the whole history of the named ticket streams.
    ///
    /// A pruned ticket is one nothing can reach again — no claim, no grant, no
    /// list entry that would resolve it. Its event log, its snapshot and its
    /// `ticket_state_cache` row therefore go together, so a later projection
    /// rebuild cannot resurrect a half-record from a surviving snapshot. The
    /// three deletes run in one transaction: a partial prune would leave a
    /// snapshot whose event log is gone, which is exactly the replay baseline
    /// corruption the compaction code guards against.
    ///
    /// Streams are addressed by ticket id; ids with no rows are a no-op, so a
    /// repeated pass over an already-pruned store returns zero.
    pub async fn delete_ticket_streams(&self, ticket_ids: &[String]) -> Result<InvitePruneStats> {
        if ticket_ids.is_empty() {
            return Ok(InvitePruneStats::default());
        }

        let conn = self.connection().await;
        let tx = conn.unchecked_transaction()?;

        let mut stats = InvitePruneStats::default();
        for ticket_id in ticket_ids {
            let stream_id = format!("ticket:{ticket_id}");
            let deleted = tx.execute(
                "DELETE FROM events WHERE stream_id = ?1",
                params![stream_id],
            )?;
            tx.execute(
                "DELETE FROM snapshots WHERE stream_id = ?1",
                params![stream_id],
            )?;
            tx.execute(
                "DELETE FROM ticket_state_cache WHERE stream_id = ?1",
                params![stream_id],
            )?;
            if deleted > 0 {
                stats.tickets_pruned += 1;
                stats.events_deleted += deleted as i64;
            }
        }

        tx.commit()?;
        Ok(stats)
    }
}

// ── Event stream compaction ──────────────────────────────────────────────────

/// Aggregate result of one compaction pass.
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct CompactionStats {
    /// Number of terminal streams whose pre-snapshot events were deleted.
    pub streams_compacted: usize,
    /// Number of active streams whose old pre-snapshot events were folded into
    /// the surviving snapshot.
    pub streams_folded: usize,
    /// Total number of events deleted across all streams.
    pub events_deleted: i64,
}

/// Minimum number of old pre-snapshot events an active stream must hold before
/// snapshot-fold compaction is worthwhile.
pub const NON_TERMINAL_COMPACTION_MIN_EVENTS: i64 = 200;

/// Materialized state of a stream, decoded from its latest snapshot.
enum StreamState {
    Ticket(TicketState),
    Peer(PeerAccessState),
    Trust(TrustState),
}

impl StreamState {
    fn is_terminal(&self) -> bool {
        match self {
            Self::Ticket(state) => state.is_terminal(),
            Self::Peer(state) => state.active_grants == 0 && !state.whitelisted,
            Self::Trust(state) => state.grants.is_empty() && !state.include_in_new_spaces,
        }
    }
}

fn parse_stream_state(stream_id: &str, state_json: &str) -> Option<StreamState> {
    if stream_id.starts_with("ticket:") {
        serde_json::from_str::<TicketState>(state_json)
            .ok()
            .map(StreamState::Ticket)
    } else if stream_id.starts_with("peer:") {
        serde_json::from_str::<PeerAccessState>(state_json)
            .ok()
            .map(StreamState::Peer)
    } else if stream_id.starts_with("trust:") {
        serde_json::from_str::<TrustState>(state_json)
            .ok()
            .map(StreamState::Trust)
    } else {
        None
    }
}

/// Classify a stream's materialized state (JSON) as terminal for compaction.
///
/// Terminal means the stream cannot transition again, so all pre-snapshot events
/// older than the retention window are safe to delete. Sync streams, unrecognised
/// stream ids and unparseable state JSON are treated as non-terminal (never
/// deleted).
pub fn is_terminal_stream(stream_id: &str, state_json: &str) -> bool {
    parse_stream_state(stream_id, state_json).is_some_and(|state| state.is_terminal())
}

/// Whether a snapshot state belongs to an active stream, whose old pre-snapshot
/// events can be folded into that snapshot without losing state.
fn is_foldable_active_stream(stream_id: &str, state_json: &str) -> bool {
    parse_stream_state(stream_id, state_json).is_some_and(|state| !state.is_terminal())
}

fn retention_cutoff(retention_days: i64) -> String {
    (chrono::Utc::now() - chrono::Duration::days(retention_days))
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn load_snapshot_rows(tx: &rusqlite::Transaction<'_>) -> Result<Vec<(String, String, i64)>> {
    let mut stmt = tx.prepare("SELECT stream_id, state, last_sequence FROM snapshots")?;
    let rows = stmt.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, i64>(2)?,
        ))
    })?;

    let mut snapshots = Vec::new();
    for row in rows {
        snapshots.push(row?);
    }
    Ok(snapshots)
}

fn count_pre_snapshot_events(
    tx: &rusqlite::Transaction<'_>,
    stream_id: &str,
    last_sequence: i64,
    cutoff: &str,
) -> Result<i64> {
    Ok(tx.query_row(
        "SELECT COUNT(*) FROM events \
         WHERE stream_id = ?1 AND sequence <= ?2 AND created_at <= ?3",
        params![stream_id, last_sequence, cutoff],
        |row| row.get(0),
    )?)
}

fn delete_pre_snapshot_events(
    tx: &rusqlite::Transaction<'_>,
    stream_id: &str,
    last_sequence: i64,
    cutoff: &str,
) -> Result<usize> {
    Ok(tx.execute(
        "DELETE FROM events \
         WHERE stream_id = ?1 AND sequence <= ?2 AND created_at <= ?3",
        params![stream_id, last_sequence, cutoff],
    )?)
}

impl SqliteTicketStore {
    /// Delete pre-snapshot events older than `retention_days` for every stream
    /// that has reached a terminal state, in a single SQLite transaction.
    ///
    /// Only events with `sequence <= snapshot.last_sequence` are eligible, so the
    /// snapshot always remains a valid replay baseline. Events younger than the
    /// retention window and all post-snapshot events are preserved.
    pub async fn compact_terminal_streams(&self, retention_days: i64) -> Result<CompactionStats> {
        let cutoff = retention_cutoff(retention_days);

        let conn = self.connection().await;
        let tx = conn.unchecked_transaction()?;

        let mut stats = CompactionStats::default();
        for (stream_id, state_json, last_sequence) in load_snapshot_rows(&tx)? {
            if !is_terminal_stream(&stream_id, &state_json) {
                continue;
            }
            let deleted = delete_pre_snapshot_events(&tx, &stream_id, last_sequence, &cutoff)?;
            if deleted > 0 {
                tracing::info!(
                    stream_id = %stream_id,
                    events_deleted = deleted,
                    "compaction"
                );
                stats.streams_compacted += 1;
                stats.events_deleted += deleted as i64;
            }
        }

        tx.commit()?;
        Ok(stats)
    }

    /// Fold old pre-snapshot events of active streams into their surviving
    /// snapshot, in a single SQLite transaction.
    ///
    /// A stream is eligible when its snapshot state is non-terminal and more than
    /// [`NON_TERMINAL_COMPACTION_MIN_EVENTS`] events at or before
    /// `snapshot.last_sequence` are older than the retention window. Reducers are
    /// pure `(State, Event) -> State` functions, so replaying the surviving
    /// snapshot plus post-snapshot events reproduces the full-replay state.
    pub async fn compact_active_streams(&self, retention_days: i64) -> Result<CompactionStats> {
        let cutoff = retention_cutoff(retention_days);

        let conn = self.connection().await;
        let tx = conn.unchecked_transaction()?;

        let mut stats = CompactionStats::default();
        for (stream_id, state_json, last_sequence) in load_snapshot_rows(&tx)? {
            if !is_foldable_active_stream(&stream_id, &state_json) {
                continue;
            }
            let eligible = count_pre_snapshot_events(&tx, &stream_id, last_sequence, &cutoff)?;
            if eligible <= NON_TERMINAL_COMPACTION_MIN_EVENTS {
                continue;
            }
            let deleted = delete_pre_snapshot_events(&tx, &stream_id, last_sequence, &cutoff)?;
            if deleted > 0 {
                tracing::info!(
                    stream_id = %stream_id,
                    events_deleted = deleted,
                    "snapshot-fold compaction"
                );
                stats.streams_folded += 1;
                stats.events_deleted += deleted as i64;
            }
        }

        tx.commit()?;
        Ok(stats)
    }

    /// Run both compaction passes: terminal deletion, then the non-terminal
    /// snapshot fold.
    pub async fn compact_streams(&self, retention_days: i64) -> Result<CompactionStats> {
        let mut stats = self.compact_terminal_streams(retention_days).await?;
        let folded = self.compact_active_streams(retention_days).await?;
        stats.streams_folded += folded.streams_folded;
        stats.events_deleted += folded.events_deleted;
        Ok(stats)
    }

    /// RFC 3339 timestamp of the most recently appended event, if any.
    pub async fn latest_event_created_at(&self) -> Result<Option<String>> {
        let conn = self.connection().await;
        Ok(conn
            .query_row("SELECT MAX(created_at) FROM events", [], |row| row.get(0))
            .optional()?)
    }

    /// Largest event id currently stored, or `None` when the store is empty.
    pub async fn max_event_id(&self) -> Result<Option<i64>> {
        let conn = self.connection().await;
        Ok(conn
            .query_row("SELECT MAX(id) FROM events", [], |row| row.get(0))
            .optional()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ticket_terminal_states() {
        assert!(is_terminal_stream("ticket:ticket-1", "\"Revoked\""));
        assert!(is_terminal_stream("ticket:ticket-1", "\"Expired\""));
        assert!(!is_terminal_stream(
            "ticket:ticket-1",
            "{\"Pending\":{\"use_count\":0,\"max_uses\":1,\"entitlement_count\":0}}"
        ));
        assert!(!is_terminal_stream("ticket:ticket-1", "garbage"));
    }

    #[test]
    fn peer_terminal_states() {
        assert!(is_terminal_stream(
            "peer:node-1",
            "{\"active_grants\":0,\"whitelisted\":false}"
        ));
        assert!(!is_terminal_stream(
            "peer:node-1",
            "{\"active_grants\":1,\"whitelisted\":true}"
        ));
        assert!(!is_terminal_stream(
            "peer:node-1",
            "{\"active_grants\":0,\"whitelisted\":true}"
        ));
    }

    #[test]
    fn trust_terminal_states() {
        assert!(is_terminal_stream("trust:a:b", "{\"grants\":{}}"));
        // A creation-time default outlives its edges, so the stream keeps its row.
        assert!(!is_terminal_stream(
            "trust:a:b",
            "{\"grants\":{},\"include_in_new_spaces\":true}"
        ));
        assert!(!is_terminal_stream(
            "trust:a:b",
            "{\"grants\":{\"s1\":{\"capabilities\":{\"can_discover\":true,\"can_sync_from\":false},\"bundle_id\":null}}}"
        ));
    }

    #[test]
    fn unknown_stream_prefix_is_not_terminal() {
        assert!(!is_terminal_stream("unknown:xyz", "\"Revoked\""));
    }

    #[test]
    fn active_stream_states_are_foldable() {
        assert!(is_foldable_active_stream(
            "ticket:ticket-1",
            "{\"Pending\":{\"use_count\":0,\"max_uses\":1,\"entitlement_count\":0}}"
        ));
        assert!(is_foldable_active_stream(
            "ticket:ticket-1",
            "{\"Claimed\":{\"use_count\":1,\"max_uses\":1}}"
        ));
        assert!(is_foldable_active_stream(
            "peer:node-1",
            "{\"active_grants\":1,\"whitelisted\":false}"
        ));
        assert!(is_foldable_active_stream(
            "trust:a:b",
            "{\"grants\":{\"s1\":{\"capabilities\":{\"can_discover\":true,\"can_sync_from\":false},\"bundle_id\":null}}}"
        ));
    }

    #[test]
    fn terminal_unknown_and_unparseable_states_are_not_foldable() {
        assert!(!is_foldable_active_stream("ticket:ticket-1", "\"Revoked\""));
        assert!(!is_foldable_active_stream(
            "peer:node-1",
            "{\"active_grants\":0,\"whitelisted\":false}"
        ));
        assert!(!is_foldable_active_stream("trust:a:b", "{\"grants\":{}}"));
        assert!(!is_foldable_active_stream(
            "sync:share-1",
            "\"WatcherStarted\""
        ));
        assert!(!is_foldable_active_stream("unknown:xyz", "{}"));
        assert!(!is_foldable_active_stream("ticket:ticket-1", "garbage"));
    }
}
