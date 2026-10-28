# REASONS Canvas — ES Phase B: Projection Cache Layer

| Field       | Value                                                                                             |
| ----------- | ------------------------------------------------------------------------------------------------- |
| Canvas ID   | GGQPA-XXX-202605062330-[Canvas]-es-phase-b-projection-caches                                      |
| Story       | `spdd/archive/User-story-12/requirements/[User-story-12]full-event-sourcing-migration.md` Phase B |
| Status      | Implemented                                                                                       |
| Norms       | `spdd/template/backend-norms.md`                                                                  |
| Safeguards  | `spdd/template/global-safeguards.md`                                                              |
| Predecessor | `spdd/prompt/GGQPA-XXX-202605060910-[Canvas]-es-phase-a-completion.md`                            |

---

## R — Requirement

Phase B adds replayable read-model caches that can be rebuilt entirely from the
event log while legacy mutable tables remain authoritative for writes.

Required scope:

1. `ticket_state_cache(stream_id, state_json, last_sequence, updated_at)` built
   by replaying `TicketReducer` over `ticket:*` streams.
2. `peer_state_cache(stream_id, state_json, last_sequence, updated_at)` built by
   replaying `PeerAccessReducer` over `peer:*` streams.
3. Startup rebuild of the in-memory auth whitelist from peer projections and/or
   the event log, without depending on `peer_grants` rows being present.
4. Snapshot usage for long streams (`>100` events) by activating the existing
   `snapshots` table in the replay path.

`SyncEvent::ProgressUpdated` remains out of scope here. Phase C event-only
writes and Phase D legacy-table removal also remain out of scope.

---

## E — Existing Context

- `src/store/event_store.rs` already provides append/load/snapshot primitives on
  `SqliteTicketStore`, but nothing uses snapshots at runtime.
- `src/domain/event_emitter.rs` is the only shared dual-write append seam.
- `src/lib.rs:create_app_from_endpoint()` restores whitelist state only from
  `trusted_peers.json` before this phase.
- Ticket reads still come from `issued_tickets`; peer reads still come from
  `peer_grants` plus `trusted_peers.json` plus in-memory `AuthHook` state.
- `TicketReducer` and `PeerAccessReducer` already model the state to materialize.

---

## A — Approach

### Projection Module

Add `src/store/projection_cache.rs` as the Phase B projection layer on top of
`SqliteTicketStore`.

Responsibilities:

- Replay all `ticket:*` streams into `TicketState` and upsert
  `ticket_state_cache`.
- Replay all `peer:*` streams into `PeerAccessState` and upsert
  `peer_state_cache`.
- Expose cache-backed query helpers:
  - `get_ticket_status(ticket_id)`
  - `load_ticket_state_cache(stream_id)`
  - `load_peer_state_cache(stream_id)`
  - `load_peer_access_state(node_id)`
- Expose rebuild entry points:
  - `rebuild_ticket_state_cache()`
  - `rebuild_peer_state_cache()`
  - `rebuild_projection_caches()`
  - `rebuild_auth_whitelist_from_peer_state_cache(auth)`

### Replay Strategy

- Ticket replay bootstraps from the first `TicketIssued` event, then folds the
  rest of the stream through `TicketReducer`.
- Peer replay bootstraps from `PeerAccessState::empty()` and folds through
  `PeerAccessReducer`.
- When a typed snapshot exists for a stream, replay starts from
  `last_sequence + 1` instead of from sequence 1.
- When the latest projected sequence exceeds 100, the projection writes an
  updated snapshot back to `snapshots`.

### Runtime Integration

- `event_emitter::emit()` refreshes ticket/peer projection caches for the
  streams it just appended.
- `create_app_from_endpoint()` rebuilds all caches on startup and then seeds the
  in-memory auth whitelist from `peer_state_cache`.
- Legacy write paths remain unchanged; this phase adds projection reads and
  replay support only.

### Reducer Correction Needed For Real Streams

Actual join flow emits `ConsumerBound` before `EntitlementClaimed`. For
single-use tickets that means `TicketState::Claimed` can receive a subsequent
`EntitlementClaimed`. Treat that event as a no-op in the claimed state so
projection replay matches real event streams.

---

## S — Structure

Files added or updated:

| File                                                             | Change                                                            |
| ---------------------------------------------------------------- | ----------------------------------------------------------------- |
| `packages/backend/src/sql/migrations/0003_projection_caches.sql` | Add `ticket_state_cache` and `peer_state_cache` tables            |
| `packages/backend/src/store/projection_cache.rs`                 | New replay/materialization/query layer                            |
| `packages/backend/src/store/mod.rs`                              | Export projection module                                          |
| `packages/backend/src/lib.rs`                                    | Startup rebuild + auth whitelist restoration from peer cache      |
| `packages/backend/src/domain/event_emitter.rs`                   | Refresh projections after successful event append                 |
| `packages/backend/src/domain/ticket_reducer.rs`                  | Accept `EntitlementClaimed` after claimed transition              |
| `packages/backend/tests/projection_cache_tests.rs`               | Focused cache parity, replay, snapshot, and startup rebuild tests |

---

## O — Outcomes

After Phase B:

- Ticket streams can be replayed into `ticket_state_cache`, and ticket status is
  queryable from the cache.
- Peer streams can be replayed into `peer_state_cache`, and whitelist/trust
  state is queryable from the cache.
- Startup can restore `AuthHook` whitelist state from peer events even when the
  legacy `peer_grants` table is empty.
- Long-running ticket/peer streams now use the previously-unused snapshot table
  as a replay checkpoint.
- Legacy mutable tables still own writes, so Phase C can later cut readers and
  writers over incrementally.

---

## N — Norms Compliance

- Module boundaries stay in persistence/runtime startup layers; no frontend
  surface changes.
- Projection updates remain additive and non-destructive.
- No Phase C event-only mutations or Phase D table removals are introduced.
- No A.7 `SyncEvent::ProgressUpdated` throttle decision is implemented.

---

## S — Safeguards

- Snapshot deserialization is typed per stream kind; if an older snapshot row
  does not match the expected state shape, replay falls back to the event log.
- Startup auth restoration only adds peers to an empty/fresh `AuthHook`; it does
  not change the legacy `peer_grants` enforcement behavior.
- Cache writes are idempotent upserts keyed by `stream_id`.
- `event_emitter::emit()` still keeps event append as the critical step; cache
  refresh failures are logged and do not block the legacy write path.

---

## Test Plan

Focused coverage in `packages/backend/tests/projection_cache_tests.rs`:

- Ticket cache parity with `issued_tickets` after explicit replay.
- Cache refresh through `event_emitter::emit()` for a real claimed-ticket event
  sequence.
- Peer cache parity with legacy grant/auth/trust state after replay.
- Startup whitelist rebuild from event log alone with an empty `peer_grants`
  table.
- Snapshot creation and reuse for a `peer:*` stream longer than 100 events.
