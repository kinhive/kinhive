-- Migration 0001: trust_state_cache table for per-space directional trust model (Story 18)
CREATE TABLE IF NOT EXISTS trust_state_cache (
    stream_id TEXT PRIMARY KEY,
    state_json TEXT NOT NULL,
    last_sequence INTEGER NOT NULL,
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE INDEX IF NOT EXISTS idx_trust_state_cache_last_sequence
    ON trust_state_cache(last_sequence);
