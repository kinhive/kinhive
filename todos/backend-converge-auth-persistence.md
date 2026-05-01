# Converge Authorization Persistence Layers

## Status: COMPLETE

The work described in this TODO has already been implemented:
- `permissions.rs` (JSON-file-based) → **deleted**, replaced by `peer_grant_store.rs` (SQLite)
- `peer_grants` table added in `0001_init.sql` — stores `node_id, share_id, capability, granted_via_entitlement_id`
- `entitlement_store.rs` and `peer_grant_store.rs` both extend `SqliteTicketStore` via impl blocks
- Single `Arc<Mutex<Connection>>` backs all authorization persistence

## Architecture (Current)

```
┌────────────────────────────────────────────────────────────┐
│                   SqliteTicketStore                         │
│  (single SQLite DB, Arc<Mutex<Connection>>)                │
├────────────────────────────────────────────────────────────┤
│  ticket_store.rs      │ issued_tickets, joined_tickets     │
│  entitlement_store.rs │ entitlements table                 │
│  peer_grant_store.rs  │ peer_grants table (was JSON perms) │
└────────────────────────────────────────────────────────────┘
```

## Note on `mode` field

The `mode` ("Read"/"Write") on `issued_tickets` is NOT redundant — it determines:
1. **Iroh transport layer**: `iroh_docs::api::protocol::ShareMode::Read` vs `Write` (CRDT-level sync access)
2. **App layer**: Mapped to `GrantCapability` during entitlement claim

These are two separate enforcement layers:
- Iroh ShareMode → controls what the CRDT protocol allows (sync writes)
- GrantCapability → controls what the app-layer API permits (file operations)

Both are needed; removing `mode` would require a different mechanism to communicate the intended Iroh ShareMode.

## Original Phases (all complete)

- [x] Phase 1: Analysis — `PermissionStore` callers mapped → all replaced by `peer_grant_store.rs`
- [x] Phase 2: Migration design — `peer_grants` table in `0001_init.sql`
- [x] Phase 3: Implementation — `peer_grant_store.rs` with full CRUD
- [x] Phase 4: Verify — JSON permission file no longer created or read; all tests pass
