# Converge Authorization Persistence Layers

## Context
- Three separate persistence mechanisms handle related authorization concerns:
  - `ticket_store.rs` — SQLite-backed tickets with auto-discovered migrations
  - `entitlement_store.rs` — extension methods on `SqliteTicketStore` (already structurally coupled)
  - `permissions.rs` — JSON-file-based peer → share → capability mapping
- The permission store tracks the same peer → share → capability relationships that entitlements formalize in SQLite.
- The JSON file approach doesn't support transactions, has no migration path, and is inconsistent with the SQLite strategy used everywhere else.
- As the authorization model matures, the split between "entitlements" and "permissions" becomes a source of confusion.

## Phase 1: Analysis
- [ ] Map all callers of `PermissionStore` and their access patterns
- [ ] Map all callers of entitlement methods and their access patterns
- [ ] Identify overlap: which permission grants duplicate entitlement records
- [ ] Determine if any permission grants exist without a corresponding entitlement (and vice versa)

## Phase 2: Migration design
- [ ] Design a unified SQLite schema that covers both entitlements and peer-level grants
- [ ] Write migration SQL to import existing JSON permission data into SQLite
- [ ] Define the API surface for the merged store

## Phase 3: Implementation
- [ ] Create unified authorization store (or extend `SqliteTicketStore`)
- [ ] Migrate all `PermissionStore` callers to the SQLite-backed store
- [ ] Remove `permissions.rs` JSON persistence
- [ ] Update `share_join` and peer management flows

## Phase 4: Verify
- [ ] All integration tests pass
- [ ] E2E sync flows work with the new persistence
- [ ] JSON permission file is no longer created or read
- [ ] Existing permissions are migrated on first run

## Acceptance Criteria
- [ ] Single SQLite-backed authorization persistence layer
- [ ] No JSON-file permission storage
- [ ] Transactional consistency for authorization changes
- [ ] All tests pass
