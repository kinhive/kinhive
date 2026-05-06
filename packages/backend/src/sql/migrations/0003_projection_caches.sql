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
