# User Story 12: Full Event-Sourcing Migration — Dual-Write Removal

## Status

- State: Done
- Readiness: Verified
- Priority: High (architectural)

## Background

The event-sourcing infrastructure (domain reducers, `EventStore`, `DomainEvent` envelope, and projection caches) was delivered through ES Phases 1–4 and completed by Phases A–D. Events are now the source of truth for access state, with legacy mutable access tables removed and runtime reads served from projection caches rebuilt from the event log.

## Business Value

1. **Single source of truth** — eliminates the "three sources of truth" problem (SQLite tables + trusted_peers.json + in-memory auth whitelist).
2. **Audit trail** — every state change is recorded immutably, enabling replay, debugging, and compliance.
3. **Temporal queries** — reconstruct state at any point in time ("what was Peer X's access at 14:00?").
4. **Simplified recovery** — restart rebuilds state from events + snapshots, eliminating inconsistency bugs.

## Phases

### Phase A: Close Emission Gaps (prerequisites for Phase C)

> Goal: every state-changing operation emits a domain event.

#### A.1 — Emit whitelist/trust events

- When `auth.allow(peer_id)` is called → emit `PeerEvent::Whitelisted`
- When `auth.revoke(peer_id)` is called → emit `PeerEvent::WhitelistRevoked`
- When `trusted_peers.remember_many()` is called → emit `PeerEvent::TrustAdded` per peer
- When `trusted_peers.remove()` is called → emit `PeerEvent::TrustRemoved`
- Call sites: `join_pipeline.rs` (import_and_start_sync), `peer_service.rs` (revoke_peer, revoke_peer_share)
- Tests: extend `reducer_tests.rs` with whitelist/trust lifecycle tests

#### A.2 — Emit sync lifecycle events

- `start_bidirectional_sync` → emit `SyncEvent::WatcherStarted` + `SyncEvent::ReadSyncStarted`
- `start_read_sync_background` → emit `SyncEvent::ReadSyncStarted`
- `stop_doc` → emit `SyncEvent::WatcherStopped` / `SyncEvent::ReadSyncStopped`
- Sync progress updates → emit `SyncEvent::ProgressUpdated` (throttled at 0.05% increments and at most once per second)
- Call sites: `shares.rs`, `peer_service.rs`, `join_pipeline.rs`
- Tests: integration tests verifying event stream contains sync lifecycle

#### A.3 — Emit ticket expiry events

- When `enforce_authorization_once()` expires entitlements → emit `TicketEvent::Expired` for tickets whose last entitlement expires
- Tests: verify expired ticket produces `TicketEvent::Expired` in event log

#### A.4 — Emit WatcherStopped / AllStopped at explicit stop sites _(implemented)_

- `share_service::remove_share` calls `watchers.stop_watcher()` → emit `SyncEvent::WatcherStopped`
- After all sync for a share stops → emit `SyncEvent::AllStopped`
- Call site: `share_service.rs` (`remove_share`)
- Tests: extend reducer_tests with watcher-stop lifecycle

#### A.5 — Emit GrantCreated in entitlement claim protocol _(implemented)_

- `entitlement_claim::process` upserts a peer grant before whitelisting → emit `PeerEvent::GrantCreated`
- Implemented with `PeerEvent::GrantCreated` emitted alongside whitelist changes
- Call site: `protocol/entitlement_claim.rs` (just before `auth.allow`)
- Tests: verify GrantCreated is emitted alongside Whitelisted in claim flow

#### A.6 — Deduplicate event batches in cascade paths _(quality improvement)_

- `enforce_authorization_once` and `tickets::ticket_revoke` may emit duplicate `ReadSyncStopped` when multiple grants share the same `share_id`
- Add deduplication (by stream_id + event_type) before calling `emit()` in cascade blocks
- No new events; no behavior change — reduces event log noise

#### A.7 — Emit SyncEvent::ProgressUpdated _(implemented)_

- `sync_read_mirror_once` calls `set_progress()` at multiple points → emit `SyncEvent::ProgressUpdated`
- Throttle strategy: emit only when `processed_items / total_items` crosses a 0.05% progress increment, and never emit more than once per second for a share stream
- Design decision: keep enough per-share throttle state to enforce both the 0.05% progress threshold and one-second cooldown
- Call site: `share_service::sync_read_mirror_once` (at each `set_progress` call that has a meaningful item count)
- Tests: verify progress events are emitted and throttled correctly
- Decision recorded in `spdd/analysis/GGQPA-XXX-202605060900-[Analysis]-sync-progress-event-throttle.md`

**Acceptance criteria (Phase A — original items A.1–A.3, all met):**

- [x] Every mutation that changes peer/ticket/sync state also emits a domain event
- [x] `load_stream()` replays full lifecycle for any ticket, peer, or sync stream
- [x] No event type in the reducer is "defined but never emitted"

**Acceptance criteria (Phase A completion — items A.4–A.6):**

- [x] `WatcherStopped` and `AllStopped` emitted when `remove_share` stops the watcher
- [x] `GrantCreated` emitted in `entitlement_claim::process` alongside `Whitelisted`
- [x] No duplicate `ReadSyncStopped` events in cascade batches for the same share

**Acceptance criteria (Phase A.7 — ProgressUpdated, separate gate):**

- [x] Throttle strategy documented and agreed
- [x] `SyncEvent::ProgressUpdated` emitted at 0.05% progress increments, capped at once per second per share stream
- [x] Event log does not grow unboundedly during a long read-sync

---

### Phase B: Projection Cache Layer

> Goal: build read-model caches that can be populated entirely from events.

#### B.1 — Ticket state projection

- New table `ticket_state_cache`: `(stream_id TEXT PK, state_json TEXT, last_sequence INTEGER, updated_at TEXT)`
- Projection function: replay `TicketReducer` from events → serialize `TicketState` to cache
- Query adapters: `get_ticket_status()` reads from cache instead of `issued_tickets`
- Snapshot support: periodic snapshots for streams with >100 events

#### B.2 — Peer access projection

- New table `peer_state_cache`: `(stream_id TEXT PK, state_json TEXT, last_sequence INTEGER, updated_at TEXT)`
- Projection function: replay `PeerReducer` from events → serialize `PeerAccessState`
- Consolidate auth whitelist + trusted_peers.json + peer_grants into single cache
- On startup: rebuild in-memory `auth` whitelist from peer_state_cache

#### B.3 — Sync state projection (optional for Phase B — sync is ephemeral)

- Decision: sync state is inherently ephemeral (active tasks don't survive restart). Projection is useful only for observability/progress reporting.
- If implemented: `sync_state_cache` table for reporting only, not authoritative.
- Recommendation: defer to Phase D (observability improvements).

**Acceptance criteria (Phase B):**

- [x] `ticket_state_cache` matches `issued_tickets` for all tickets after running projection
- [x] `peer_state_cache` matches `peer_grants` + `auth` whitelist state after running projection
- [x] Startup can rebuild auth whitelist from event log alone (tested with empty peer_grants table)
- [x] Snapshot optimization: streams with >100 events use snapshots for faster replay

---

### Phase C: Remove Direct Mutations (event → projection pipeline)

> Goal: handlers stop mutating traditional tables. Events are the only write path.

#### C.1 — Strict event append + cache refresh

- Production write paths use strict event emission helpers that append events and refresh affected projection caches synchronously.
- Projection-backed helpers materialize entitlements, consumer bindings/counts, and peer grants directly from event streams.
- Legacy mutable tables remain available for tests/migrations, but production handlers/services/protocol no longer depend on them.

#### C.2 — Convert ticket handlers to event-only

- `ticket_revoke()`: emit `TicketEvent::Revoked`, remove direct `UPDATE issued_tickets`
- `update_ticket_constraints()`: emit `TicketEvent::ConstraintsUpdated`, remove direct `UPDATE`
- `issue_ticket()`: emit `TicketEvent::Issued` + `EntitlementCreated`, remove direct `INSERT`
- Reads: query `ticket_state_cache` instead of `issued_tickets`

#### C.3 — Convert peer handlers to event-only

- `revoke_peer()`: emit peer events, remove direct `DELETE peer_grants`
- `record_peer_grants()`: emit `PeerEvent::GrantCreated`, remove direct `UPSERT`
- Auth whitelist: rebuilt from events, not mutated directly

#### C.4 — Convert join pipeline to event-only

- `consume_local_ticket()`: emit `TicketEvent::ConsumerBound`, remove direct mutations
- `finalize_join()`: emit `TicketEvent::EntitlementClaimed`, remove direct mutations

**Acceptance criteria (Phase C):**

- [x] Zero direct mutations to `issued_tickets`, `entitlements`, `peer_grants`, `issued_ticket_consumers` from production handlers/services/protocol
- [x] Production reads for issued tickets, entitlements, consumer bindings/counts, and peer grants go through projection/event helpers
- [x] Event append failures propagate from Phase C write paths and refresh projection caches synchronously
- [x] Focused tests cover projected entitlement/grant materialization and event-only issue/revoke/join behavior

---

### Phase D: Remove Legacy Tables

> Goal: drop the old mutable tables, clean up dead code.

#### D.1 — Migration: drop traditional tables

- Remove `issued_tickets` table (replaced by ticket_state_cache)
- Remove `entitlements` table (state derived from events)
- Remove `peer_grants` table (replaced by peer_state_cache)
- Remove `issued_ticket_consumers` table (state derived from events)
- Keep `events` and `snapshots` tables (now authoritative)
- Keep `joined_tickets` table (needed for "which shares am I joined to?" — not yet event-sourced)

#### D.2 — Consolidate trusted peers

- Remove `trusted_peers.json` file
- Peer trust state derived from `PeerEvent::TrustAdded/Removed` events via peer_state_cache
- On startup: rebuild trusted peers from events

#### D.3 — Remove dead code

- Remove direct-mutation methods from `SqliteTicketStore` that are no longer called
- Remove `EntitlementStore` trait methods replaced by event projections
- Clean up `TrustedPeersStore` (file-based)

#### D.4 — Update specs and documentation

- Update `specs/ticket-lifecycle.md` — remove references to direct mutations
- Update `specs/authorization.md` — peer access from events
- Update `packages/backend/README.md` — architecture section

**Acceptance criteria (Phase D):**

- [x] `issued_tickets`, `entitlements`, `peer_grants`, `issued_ticket_consumers` tables no longer exist
- [x] `trusted_peers.json` no longer exists
- [x] Full backend test suite passes (unit and integration)
- [x] All specs updated to reflect event-sourced architecture

---

## Dependencies

- Phase A: no dependencies (can start immediately)
- Phase B: depends on Phase A (needs all events emitted to build projections)
- Phase C: depends on Phase B (needs projection caches to serve reads)
- Phase D: depends on Phase C (needs all reads migrated before dropping tables)

## Scope Out

- Activity events (in-memory, separate concern — keep as-is)
- Mirror state tables (`mirror_entries`, `sync_conflicts`, `read_mirror_configs`) — file sync is a different domain
- Space authors (`space_authors` table) — identity mapping, not event-sourced
- Sync state as authoritative event source — sync is inherently ephemeral

## Risk Assessment

| Risk                                             | Mitigation                                                                                             |
| ------------------------------------------------ | ------------------------------------------------------------------------------------------------------ |
| Data loss during migration                       | Phase D drops only legacy mutable access tables and tests fresh plus existing database migration paths |
| Performance regression (event replay on startup) | Snapshot optimization in Phase B                                                                       |
| Consistency bugs during cutover                  | Phase C moved production paths to strict event emission before Phase D table removal                   |
| Event schema evolution                           | Append-only log with versioned `event_type` strings enables backward-compatible evolution              |

## Related Stories

- [User-story-9] Smart Entitlement Expiry — depends on Phase A.3 (ticket expiry events)
- [User-story-6] Continuous Authorization — benefits from single-source peer access state

## Archive

- archived: 2026-10-28
