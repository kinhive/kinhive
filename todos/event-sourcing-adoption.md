# Event Sourcing Adoption

## Context
- The app currently uses direct-mutate SQLite tables (tickets, entitlements, peer_grants, mirror_state).
- Goal: track every action as an immutable event, enabling full undo and audit history.
- Constraint: no infinite history — use periodic snapshots to bound storage.
- Stack: Rust + SQLite (rusqlite), axum, single-process embedded DB.

## Research: Rust Event Sourcing Ecosystem

### Established Crates

| Crate | Downloads | SQLite? | Last Updated | Notes |
|---|---|---|---|---|
| `cqrs-es` | 127k | Via `sqlite-es` | Apr 2026 | Most mature. Axum demo exists. Aggregate/Command/Event model. |
| `sqlite-es` | 11k | **Yes** (native) | Apr 2026 | Companion to `cqrs-es`. Uses sqlx for async SQLite. |
| `esrs` | 114k | No (Postgres only) | 2024 | Good design (Prima.it). Projectors, policies, event bus. Postgres-only. |
| `eventually` | 16k | No | 2020 | Abandoned. |
| `event-sourcing` | 23k | No | 2024 | Small, experimental. |
| `kimberlite-event-sourcing` | 47 | Yes (kimberlite DB) | Apr 2026 | Very new, unproven. |

### `cqrs-es` + `sqlite-es` — Best Fit Assessment

**Pros:**
- Actively maintained, 42 versions, clean Aggregate trait design.
- `sqlite-es` provides native SQLite persistence — aligns with our rusqlite stack.
- Axum demo application available as reference.
- Clean separation: Command → Event → State projection.
- Supports Views (read models) for query-side projections.

**Cons:**
- `sqlite-es` uses `sqlx` (async runtime), not `rusqlite`. We'd need to either:
  - Add `sqlx` as a second SQLite driver (complexity, two connection pools).
  - Or write a custom `PersistedEventRepository` impl backed by `rusqlite`.
- No built-in snapshot support — events replay from the beginning per aggregate.
- Aggregate-per-stream model may not map cleanly to our cross-cutting state (e.g., a single `share_join` touches tickets, entitlements, peer_grants, trusted_peers).

### DIY Approach — Append-Only Event Table + Snapshots

A lightweight, custom approach using our existing `rusqlite` setup:

```sql
CREATE TABLE events (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    aggregate_type TEXT NOT NULL,     -- 'ticket', 'grant', 'share', 'entitlement'
    aggregate_id TEXT NOT NULL,
    event_type TEXT NOT NULL,         -- 'TicketIssued', 'GrantUpserted', 'PeerRevoked', ...
    payload TEXT NOT NULL,            -- JSON
    created_at TEXT NOT NULL,
    actor TEXT                        -- node_id or 'system'
);

CREATE TABLE snapshots (
    aggregate_type TEXT NOT NULL,
    aggregate_id TEXT NOT NULL,
    seq INTEGER NOT NULL,             -- event seq at snapshot time
    state TEXT NOT NULL,              -- JSON serialized state
    created_at TEXT NOT NULL,
    PRIMARY KEY (aggregate_type, aggregate_id)
);

CREATE INDEX idx_events_aggregate ON events(aggregate_type, aggregate_id, seq);
```

**Replay:** Load snapshot → replay events after snapshot's `seq` → derive current state.

**Snapshot policy:** Snapshot every N events per aggregate (e.g., every 50), or on a time schedule. Delete events older than the latest snapshot.

**Undo:** To undo action X, emit a compensating event (e.g., `GrantReverted`) rather than deleting the original. This preserves the audit trail while restoring previous state.

### Hybrid Approach (Recommended)

Keep current mutable tables as **read models** (projections). Add an append-only `events` table as the **write model**. Each mutation:
1. Appends event(s) to `events` table.
2. Updates the projection tables (tickets, peer_grants, etc.) in the same transaction.

This gives:
- Full audit trail and undo capability via the event log.
- Fast reads from projection tables (no replay needed for queries).
- Incremental adoption — existing code keeps working, events are added alongside.
- Snapshot + truncation keeps storage bounded.

```
┌─────────┐    ┌────────────┐    ┌──────────────┐
│ Command │───▶│ Event Log  │───▶│ Projections  │
│ (API)   │    │ (append)   │    │ (mutable)    │
└─────────┘    └────────────┘    └──────────────┘
                     │
                     ▼
               ┌───────────┐
               │ Snapshots │
               │ (periodic)│
               └───────────┘
```

## Overall Assessment

| Approach | Effort | Risk | Fit |
|---|---|---|---|
| `cqrs-es` + `sqlite-es` | Medium | Medium (sqlx conflict, aggregate mapping) | Good if willing to add sqlx |
| `cqrs-es` + custom rusqlite backend | Medium-High | Low (keep rusqlite) | Best if committed to full ES |
| DIY event table (hybrid) | Low-Medium | Low | **Best for incremental adoption** |
| Full DIY CQRS | High | Medium | Over-engineering for single-process app |

**Recommendation:** Start with the **hybrid approach** (DIY event table + existing projection tables). It gives you event sourcing benefits (audit, undo) without requiring a framework or rewriting existing persistence. If the pattern proves valuable, consider extracting an Aggregate trait and evaluating `cqrs-es` for formalization later.

## Phase 1: Event Infrastructure
- [ ] Add `events` table to SQLite migrations
- [ ] Add `snapshots` table to SQLite migrations
- [ ] Create `EventStore` module with `append_event()` and `events_since()` methods
- [ ] Define `AppEvent` enum covering ticket, entitlement, grant, and share lifecycle events
- [ ] Serialize events as JSON payloads

## Phase 2: Dual-Write Integration
- [ ] Wrap `share_join` handler to emit events alongside projection mutations
- [ ] Wrap `peer_grant_update` / `peer_share_revoke` to emit events
- [ ] Wrap ticket issuance / revocation to emit events
- [ ] Add `actor` field (node_id or API caller) to event records
- [ ] Verify all event+projection writes happen in same SQLite transaction

## Phase 3: Undo & Audit
- [ ] Implement `undo_event(seq)` that emits a compensating event and updates projections
- [ ] Add `GET /api/events` endpoint for audit log with cursor pagination
- [ ] Add `POST /api/events/undo` endpoint for undoing a specific event
- [ ] Frontend: activity feed shows event history with undo buttons

## Phase 4: Snapshot & Retention
- [ ] Implement periodic snapshot creation (every N events per aggregate)
- [ ] Implement event truncation (delete events before latest snapshot)
- [ ] Add snapshot restoration on startup (load snapshot → replay remaining events)
- [ ] Add `PRAGMA` or config for max event retention window

## Acceptance Criteria
- [ ] Every state mutation is recorded as an event
- [ ] Events can be replayed to reconstruct any aggregate's state
- [ ] Undo reverses the effect of a specific event
- [ ] Storage is bounded via snapshots + truncation
- [ ] Existing API behavior is unchanged (projections still serve reads)
- [ ] Tests cover event replay, snapshot, and undo flows
