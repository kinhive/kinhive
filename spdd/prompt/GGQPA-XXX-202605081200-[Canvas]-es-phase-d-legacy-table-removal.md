# REASONS Canvas — ES Phase D: Legacy Table and Trusted Peer Removal

| Field       | Value                                                                                             |
| ----------- | ------------------------------------------------------------------------------------------------- |
| Canvas ID   | GGQPA-XXX-202605081200-[Canvas]-es-phase-d-legacy-table-removal                                   |
| Story       | `spdd/archive/User-story-12/requirements/[User-story-12]full-event-sourcing-migration.md` Phase D |
| Status      | Completed                                                                                         |
| Norms       | `spdd/template/backend-norms.md`                                                                  |
| Safeguards  | `spdd/template/global-safeguards.md`                                                              |
| Predecessor | `spdd/prompt/GGQPA-XXX-202605071000-[Canvas]-es-phase-c-ticket-projection-and-join-cleanup.md`    |

---

## R — Requirement

Complete Phase D after Phase C moved production reads and writes to events and projections.
The legacy mutable access tables must be physically removed by migration, and runtime trust
state must come from `PeerEvent` streams instead of `trusted_peers.json`.

Required invariants:

1. Drop only `issued_ticket_consumers`, `peer_grants`, `entitlements`, and `issued_tickets`.
2. Preserve `joined_tickets`, `events`, `snapshots`, projection caches, mirror state, and space authors.
3. Keep public HTTP paths and response shapes stable while sourcing data from projections.
4. Do not recreate, read, or write the legacy mutable tables after Phase D.
5. Do not create or read `trusted_peers.json` in normal runtime or tests.

---

## E — Existing Context

- Phase C already introduced strict event emission and projection-backed read helpers.
- `SqliteTicketStore` now only keeps migration support, `next_seq`, `insert_joined`, and `list_joined`.
- Entitlement and peer-grant modules are type holders for projection/API records, not table stores.
- Startup calls `rebuild_projection_caches()` and then seeds `AuthHook` from `peer_state_cache`.
- Specs and backend README still describe mutable tables and file-based trusted peers in places.

---

## A — Approach

### Migration and Schema

Add a post-Phase-C migration that uses dependency-safe `DROP TABLE IF EXISTS` statements for:

1. `issued_ticket_consumers`
2. `peer_grants`
3. `entitlements`
4. `issued_tickets`

Keep old migrations intact for migration history; fresh databases create then immediately drop the legacy tables.
Existing databases at schema version 3 apply only the drop migration and keep all event/projection/joined state.

### Runtime and Store Cleanup

- Keep projection materializers as the only ticket, entitlement, grant, trust, and whitelist read surface.
- Remove unused row/table conversion helpers tied to the deleted `peer_grants` table.
- Preserve shared record types and re-exports because public API/tests consume them.
- Keep joined-ticket persistence because it remains explicitly out of Phase D event-sourcing scope.

### Tests

- Assert fresh migrations remove the four legacy tables and preserve joined/event/projection tables.
- Add an existing-DB migration test that seeds legacy tables plus a joined row, applies migrations, and verifies only the legacy tables are removed.
- Keep startup/auth tests proving peer whitelist/trust rebuilds from `PeerEvent::Whitelisted` and `PeerEvent::TrustAdded` without a `trusted_peers.json` file.

### Documentation

Update living specs and backend architecture docs to describe the event log/projection caches as authoritative for ticket/access state.
Mark Phase D acceptance complete only after verification commands pass, then regenerate the requirements dashboard.

---

## S — Safeguards

- Never drop `joined_tickets`, `events`, `snapshots`, projection caches, mirror state, or space author tables.
- Do not add compatibility shims that recreate deleted legacy tables.
- Preserve endpoint paths and response shapes.
- Convert obsolete coverage to event/projection or migration assertions instead of deleting it.

---

## O — Outcome Evidence

Verified during implementation:

- Phase D migration tests pass for fresh databases and existing Phase C databases.
- `cargo fmt --manifest-path packages/backend/Cargo.toml --all -- --check` passes.
- `cargo clippy --manifest-path packages/backend/Cargo.toml -- -D warnings` passes.
- `cargo test --manifest-path packages/backend/Cargo.toml --quiet` passes.
- Changed Markdown passes Prettier check and `requirements/README.md` was regenerated.
