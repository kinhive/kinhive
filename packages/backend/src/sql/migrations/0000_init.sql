-- Event-sourced ticket and peer access schema.

CREATE TABLE IF NOT EXISTS schema_migrations (
    version INTEGER PRIMARY KEY,
    name TEXT NOT NULL,
    applied_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS joined_tickets (
    id TEXT PRIMARY KEY,
    share_id TEXT NOT NULL,
    ticket TEXT NOT NULL,
    joined_at TEXT NOT NULL,
    root_path TEXT,
    issued_ticket_id TEXT
);

CREATE INDEX IF NOT EXISTS idx_joined_tickets_share
    ON joined_tickets(share_id);

CREATE TABLE IF NOT EXISTS events (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    stream_id TEXT NOT NULL,
    event_type TEXT NOT NULL,
    payload TEXT NOT NULL,
    metadata TEXT,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    sequence INTEGER NOT NULL
);

CREATE UNIQUE INDEX IF NOT EXISTS idx_events_stream_seq
    ON events(stream_id, sequence);
CREATE INDEX IF NOT EXISTS idx_events_type
    ON events(event_type);
CREATE INDEX IF NOT EXISTS idx_events_created
    ON events(created_at);

CREATE TABLE IF NOT EXISTS snapshots (
    stream_id TEXT PRIMARY KEY,
    state TEXT NOT NULL,
    last_sequence INTEGER NOT NULL,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE TABLE IF NOT EXISTS ticket_state_cache (
    stream_id TEXT PRIMARY KEY,
    state_json TEXT NOT NULL,
    last_sequence INTEGER NOT NULL,
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE INDEX IF NOT EXISTS idx_ticket_state_cache_last_sequence
    ON ticket_state_cache(last_sequence);

CREATE TABLE IF NOT EXISTS peer_state_cache (
    stream_id TEXT PRIMARY KEY,
    state_json TEXT NOT NULL,
    last_sequence INTEGER NOT NULL,
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE INDEX IF NOT EXISTS idx_peer_state_cache_last_sequence
    ON peer_state_cache(last_sequence);
