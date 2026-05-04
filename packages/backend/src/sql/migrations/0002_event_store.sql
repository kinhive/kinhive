-- Event sourcing: append-only event log and snapshot cache.
-- Events are grouped by stream_id (e.g. "ticket:{id}", "peer:{node_id}").
-- Sequence numbers are per-stream, monotonically increasing.

CREATE TABLE IF NOT EXISTS events (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    stream_id   TEXT NOT NULL,
    event_type  TEXT NOT NULL,
    payload     TEXT NOT NULL,
    metadata    TEXT,
    created_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    sequence    INTEGER NOT NULL
);

CREATE UNIQUE INDEX IF NOT EXISTS idx_events_stream_seq ON events(stream_id, sequence);
CREATE INDEX IF NOT EXISTS idx_events_type ON events(event_type);
CREATE INDEX IF NOT EXISTS idx_events_created ON events(created_at);

-- Snapshots cache the materialized state of a stream at a given sequence.
-- Used for fast recovery: load snapshot, replay events after last_sequence.

CREATE TABLE IF NOT EXISTS snapshots (
    stream_id       TEXT PRIMARY KEY,
    state           TEXT NOT NULL,
    last_sequence   INTEGER NOT NULL,
    created_at      TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);
