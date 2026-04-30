-- Core tables for ticket-based sharing and entitlement authorization.
--
-- NOTE: PRAGMA foreign_keys is connection-scoped in SQLite — setting it here
-- has no effect on future connections. The actual enablement is in
-- SqliteTicketStore::load() via pragma_update("foreign_keys", "ON").

CREATE TABLE IF NOT EXISTS issued_tickets (
    id TEXT PRIMARY KEY,
    share_id TEXT NOT NULL,
    mode TEXT NOT NULL,
    ticket TEXT NOT NULL UNIQUE,
    status TEXT NOT NULL DEFAULT 'pending',
    created_at TEXT NOT NULL,
    expires_at TEXT,
    use_count INTEGER NOT NULL DEFAULT 0,
    constraints TEXT NOT NULL DEFAULT '[{"type":"max_uses","max":1}]',
    cedar_policy TEXT
);

CREATE TABLE IF NOT EXISTS joined_tickets (
    id TEXT PRIMARY KEY,
    share_id TEXT NOT NULL,
    ticket TEXT NOT NULL,
    joined_at TEXT NOT NULL,
    root_path TEXT,
    issued_ticket_id TEXT
);

CREATE INDEX IF NOT EXISTS idx_issued_tickets_share
    ON issued_tickets(share_id);
CREATE INDEX IF NOT EXISTS idx_issued_tickets_status
    ON issued_tickets(status);
CREATE UNIQUE INDEX IF NOT EXISTS idx_issued_tickets_ticket
    ON issued_tickets(ticket);
CREATE INDEX IF NOT EXISTS idx_joined_tickets_share
    ON joined_tickets(share_id);

-- Per-ticket consumer tracking (which peers used a ticket).
CREATE TABLE IF NOT EXISTS issued_ticket_consumers (
    ticket_id TEXT NOT NULL,
    consumer_peer_id TEXT NOT NULL,
    joined_at TEXT NOT NULL,
    PRIMARY KEY (ticket_id, consumer_peer_id)
);

CREATE INDEX IF NOT EXISTS idx_ticket_consumers_ticket
    ON issued_ticket_consumers(ticket_id);

-- Entitlement records: decouples authorization from Iroh transport tickets.
-- Each entitlement is a unique grant that can be bound to a single nodeId.
CREATE TABLE IF NOT EXISTS entitlements (
    entitlement_id TEXT PRIMARY KEY,
    issued_ticket_id TEXT NOT NULL
        REFERENCES issued_tickets(id) ON DELETE CASCADE,
    grantee_node_id TEXT,
    status TEXT NOT NULL DEFAULT 'pending',
    max_uses INTEGER NOT NULL DEFAULT 1,
    use_count INTEGER NOT NULL DEFAULT 0,
    expires_at TEXT,
    created_at TEXT NOT NULL,
    cedar_policy TEXT
);

CREATE INDEX IF NOT EXISTS idx_entitlements_ticket
    ON entitlements(issued_ticket_id);
CREATE INDEX IF NOT EXISTS idx_entitlements_grantee
    ON entitlements(grantee_node_id);

-- Prevent duplicate active entitlements for the same ticket+node combination.
CREATE UNIQUE INDEX IF NOT EXISTS idx_entitlements_ticket_grantee
    ON entitlements(issued_ticket_id, grantee_node_id)
    WHERE grantee_node_id IS NOT NULL;

-- Peer grants: persistent, mutable access control for known peers.
-- Replaces the JSON-based PermissionStore with SQLite for the app-layer
-- permission enforcement tier.  Transport-layer gating (auth whitelist,
-- TrustedPeersStore) remains separate.
CREATE TABLE IF NOT EXISTS peer_grants (
    node_id TEXT NOT NULL,
    share_id TEXT NOT NULL,
    capability TEXT NOT NULL DEFAULT 'read',
    granted_via_entitlement_id TEXT,
    granted_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    PRIMARY KEY (node_id, share_id)
);

CREATE INDEX IF NOT EXISTS idx_peer_grants_share
    ON peer_grants(share_id);
CREATE INDEX IF NOT EXISTS idx_peer_grants_node
    ON peer_grants(node_id);
