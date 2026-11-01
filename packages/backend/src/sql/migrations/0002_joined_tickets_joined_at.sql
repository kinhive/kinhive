-- Migration 0002: /api/tickets/joined returns rows ordered by joined_at DESC, and the
-- only index on this table is (share_id), so SQLite builds a temp B-tree over the whole
-- table on every call. The list is short today; the index costs one B-tree insert per join.
CREATE INDEX IF NOT EXISTS idx_joined_tickets_joined_at
    ON joined_tickets(joined_at DESC);
