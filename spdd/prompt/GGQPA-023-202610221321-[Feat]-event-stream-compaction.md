# REASONS Canvas: Event Stream Compaction and Snapshot-Based Cleanup

## Linked Work Items

- Story 23 — `requirements/[User-story-23]event-stream-compaction-and-cleanup.md` (primary).
- Story 12 (event sourcing migration) — Done; provides the `events`/`snapshots` schema.
- Story 47 (SQLite VACUUM on idle) — Draft; future shared idle detector.
- Analysis: `spdd/analysis/GGQPA-023-202610221321-[Analysis]-event-stream-compaction.md`.

## R — Requirements

### Goal

Compact terminal-state event streams during idle periods or on demand so the append-only event store stops growing unboundedly, without impacting active operations.

### In Scope

- Terminal-state detection for ticket (`Revoked`/`Expired`), peer (no active grants and not whitelisted), and trust (empty grants) streams, read from the latest snapshot state.
- Deletion of pre-snapshot events older than `EVENT_STREAM_RETENTION_DAYS` (default 90). Activity-log preservation is dropped (the in-memory activity log holds no `event_id` reference — see Consistency Findings).
- `EVENT_STREAM_RETENTION_DAYS`, `COMPACTION_IDLE_THRESHOLD_SECS`, `COMPACTION_INTERVAL_DAYS`, `COMPACTION_EVENT_THRESHOLD` env vars.
- Idle detector (last-event + last-API-request timestamps) and `POST /api/admin/compact` on-demand trigger returning `CompactionStats`.
- `tracing::info!` logging with `stream_id` + `events_deleted`.
- Atomic compaction (single SQLite transaction), run in a background task (non-blocking).

### Out of Scope

- Non-terminal snapshot-fold compaction (Phase 3 — deferred to a follow-up increment).
- Real-time event backpressure, cross-node replication compaction, SQLite `VACUUM` (Story 47), external archival (Story 26).

### Acceptance Criteria

- [ ] Given a terminal ticket/peer/trust stream, When compaction runs, Then all pre-snapshot events older than the retention period are deleted in one transaction.
- [ ] Given a stream with events younger than the retention period, When compaction runs, Then those events are preserved.
- [ ] Given a stream with a snapshot at `last_sequence = S`, When compaction runs, Then no event with `sequence > S` is deleted.
- [ ] Given an idle system past the interval/event thresholds, When the idle detector fires, Then compaction runs in the background without blocking API traffic.
- [ ] Given `POST /api/admin/compact`, When invoked, Then compaction runs immediately and returns streams-compacted + events-deleted stats.
- [ ] Given a second compaction over already-compacted streams, When it runs, Then it is a no-op (idempotent).
- [ ] Given a non-terminal stream, When compaction runs in Phase 1–2, Then it is skipped (only terminal streams are compacted).

### Non-functional Requirements

- Performance: compaction runs off the request path; terminal DELETE is an indexed range delete (`idx_events_created`).
- Security: `POST /api/admin/compact` matches existing admin-route conventions (no elevated data exposure).
- Observability: `tracing::info!("compaction", stream_id, events_deleted)`; `CompactionStats` returned by the endpoint.

## E — Entities

```mermaid
classDiagram
    class events {
      +i64 id
      +string stream_id
      +string event_type
      +string payload
      +string metadata
      +string created_at
      +i64 sequence
    }
    class snapshots {
      +string stream_id
      +string state
      +i64 last_sequence
      +string created_at
    }
    class CompactionStats {
      +usize streams_compacted
      +i64 events_deleted
    }
    events "many" --> "1" snapshots : folded below last_sequence
```

- **events** — append-only log; one row per emitted event, per-stream `sequence`. Invariant: `(stream_id, sequence)` unique; `sequence` is contiguous per stream. Owned by `event_store.rs`.
- **snapshots** — one row per stream (`stream_id` PK), the materialized state at `last_sequence`. Owned by `event_store.rs`.
- **CompactionStats** — return value of the compaction pass and the admin endpoint body. New; owned by the compaction module.

## A — Approach

### Chosen Strategy

Add compaction as a new operation on `EventStore` (a terminal-only DELETE with retention + `sequence <= snapshot.last_sequence` guard, executed in one SQLite transaction), driven by a new `CompactionService` that scans streams-with-snapshots, classifies each as terminal/non-terminal from its snapshot `state`, and returns `CompactionStats`. Two triggers: a background `IdleDetector` (last-event + last-API-request timestamps, threshold + interval/event-count gates) and a `POST /api/admin/compact` handler. Non-terminal snapshot-fold is deferred to Phase 3.

### Rejected Alternatives

- **Snapshot-fold for all streams now** — rejected: folding active streams is the riskier half (the story's own risk table flags wrong-state-from-fold as Medium) and adds little storage win until terminal streams are already reclaimed.
- **Inline compaction in `emit_strict`** — rejected: explicitly forbidden by the story ("does NOT run inline with `emit_strict()`").
- **Persisting the activity log to enable event preservation** — rejected for this increment: the activity log is an in-memory ring buffer with no `event_id`; adding persistence is an unrelated change. (Confirmed pending user answer to Open Question 1.)

### Migration / Rollout

- No schema migration needed for Phase 1–2: `events` + `snapshots` already carry `sequence`/`created_at`/`last_sequence`. No new tables.
- New env vars default to the story's values, so existing deployments keep today's behavior (compaction off unless idle thresholds met, retention 90 days).
- Rollback = revert the commit; compaction is additive and reversible (deletes only old, pre-snapshot events that would otherwise have been replayed from the snapshot anyway).

## S — Structure

### Module / Package Layout

- `packages/backend/src/store/` — persistence; `event_store.rs` gains compaction queries.
- `packages/backend/src/services/` — orchestration; new `compaction` service module.
- `packages/backend/src/handlers/` — axum routes; new admin compact route.
- `packages/backend/src/config.rs` — new env vars.

### New Files

- `packages/backend/src/services/compaction.rs` — `CompactionStats`, `CompactionService`, idle-detector struct (data + logic).
- `packages/backend/src/handlers/admin.rs` (or extend existing admin module) — `POST /api/admin/compact`.

### Modified Files

- `packages/backend/src/store/event_store.rs` — add `compact_terminal_streams(&self, retention_days) -> Result<CompactionStats>` and helpers to enumerate streams-with-snapshots and detect terminal state from snapshot `state`.
- `packages/backend/src/config.rs` — add `event_stream_retention_days`, `compaction_idle_threshold_secs`, `compaction_interval_days`, `compaction_event_threshold`.
- `packages/backend/src/lib.rs` — register the compaction background task + admin route.

### External Contracts

- New endpoint: `POST /api/admin/compact` → `200 { streams_compacted: usize, events_deleted: i64 }`.
- No DB table changes; no change to `emit_strict` or the event wire format.
- New env vars: `EVENT_STREAM_RETENTION_DAYS` (90), `COMPACTION_IDLE_THRESHOLD_SECS` (120), `COMPACTION_INTERVAL_DAYS` (30), `COMPACTION_EVENT_THRESHOLD` (5000).

## O — Operations

```rust
// event_store.rs (extend SqliteTicketStore)
pub async fn compact_terminal_streams(&self, retention_days: i64) -> Result<CompactionStats>;
```

- Preconditions: `retention_days > 0`; call site holds no other open transaction on the same connection.
- Postconditions: for every terminal stream with a snapshot, all events with `sequence <= snapshot.last_sequence` and `created_at < now - retention_days` are deleted; returns aggregate stats.
- Side effects: `DELETE` on `events`; `tracing::info!` per stream.
- Error modes: returns `Err` on SQLite failure (transaction rolled back — no partial delete).

```rust
// event_store.rs
async fn streams_with_snapshots(&self) -> Result<Vec<(String /*stream_id*/, String /*state*/, i64 /*last_sequence*/)>>;
```

- Preconditions: none.
- Postconditions: lists `snapshots` joined with nothing else (one row per snapshot).
- Side effects: none (read-only).

```rust
// services/compaction.rs
pub fn is_terminal_stream(stream_id: &str, state_json: &str) -> bool;
```

- Preconditions: `state_json` is the snapshot `state` string for `stream_id`.
- Postconditions: true iff ticket `Revoked|Expired`, peer `active_grants==0 && !whitelisted`, or trust `grants.is_empty()`.
- Side effects: none.
- Error modes: parse failure → treat as non-terminal (skip) and log a warning — never delete on a state we cannot parse.

```rust
// services/compaction.rs
pub async fn run_compaction(state: Arc<AppState>) -> Result<CompactionStats>;
```

- Preconditions: `AppState.ticket_store` available.
- Postconditions: performs one terminal-only pass, returns stats.
- Side effects: DB deletes (via `compact_terminal_streams`), `tracing` logs.

```rust
// handlers/admin.rs
#[utoipa::path(post, path = "/api/admin/compact")]
pub async fn compact_now(State(state): State<Arc<AppState>>) -> Json<CompactionStats>;
```

- Preconditions: request reaches the admin router.
- Postconditions: triggers `run_compaction`, returns stats.
- Side effects: background compaction (non-blocking spawn or immediate awaited pass — decide at implementation; prefer immediate for a manual trigger).
- Error modes: maps `Err` to a 500 response.

Call sequence (idle path): `IdleDetector::tick` (on a timer) → `run_compaction` → `compact_terminal_streams` → per-stream DELETE in one transaction → `tracing::info!`.

## N — Norms

- Config via `env_parse::<T>(key).unwrap_or(default)` with `log_effective()` (established in `config.rs`).
- Error handling: `anyhow::Result`; `map_err(|e| anyhow!("..."))` (established in `event_store.rs`).
- Logging: `tracing` macros, not `println!` (Story 31 established this; see `log_effective`).
- Tests: cargo-nextest; unit tests for pure logic (`is_terminal_stream`, thresholds) and integration tests under `packages/backend/tests/` for the DELETE behavior. Every test file needs a `/// Spec:` doc link (CI `check-spec-links` gate).
- SPDD: full flow (this Canvas); commit trailers `SPDD: full` + `Instructions-Read` when implementing.

## S — Safeguards

### Unit Tests

- `is_terminal_stream` — ticket Revoked/Expired true, active false; peer no-grants-not-whitelisted true, whitelisted false, has-grants false; trust empty-grants true, non-empty false; malformed JSON → false.
- `IdleDetector` threshold math — idle+time, idle+event-count, non-idle → no trigger.

### Integration / Contract Tests

- Terminal ticket stream compacted after retention; events newer than retention preserved; `sequence > snapshot.last_sequence` preserved.
- Active (non-terminal) stream skipped in Phase 1–2.
- Compaction idempotent (second run deletes 0).
- `POST /api/admin/compact` returns correct stats.
- Snapshot still loads and reducer replay from `(snapshot, events_after)` equals full replay (regression guard; full equivalence test deferred with Phase 3 but a smoke check is cheap).

### Static / Lint Rules

- `cargo fmt --check`, `cargo clippy --tests -- -D warnings`.

### Observability

- `tracing::info!("compaction", stream_id, events_deleted)` per stream; `CompactionStats` logged at the end of a pass; idle-detector state logged on transition.

### Rollback Plan

- Revert the commit. Deletion only touches old pre-snapshot events; snapshots and post-snapshot events are untouched, so replay correctness is preserved. No schema change means no migration to unwind.

## Consistency Findings

- **Activity-log preservation — RESOLVED (dropped).** The story's "Activity Log Preservation" section and its `NOT IN (SELECT event_id FROM activity …)` clause are unmoot: `activity.rs` is in-memory with no `event_id` column and no persisted table, so there is nothing to preserve. User approved dropping it (no persistence card needed).
- **Idle detector — RESOLVED (standalone).** No "last API request" tracking existed; a minimal standalone detector was introduced (axum middleware + DB-derived last-event/count). Refactor to share with Story 47 (VACUUM) when that story lands.
- **Non-terminal compaction — RESOLVED (deferred).** Story Phase 3 (snapshot-fold for active streams) is out of scope for the first increment; Phases 1–2 first.

## Implementation Outcome — Phase 3 (non-terminal snapshot fold)

- `compact_active_streams` folds old pre-snapshot events of active streams into the
  surviving snapshot; `compact_streams` runs it after the terminal pass, and
  `run_compaction` (idle loop and `POST /api/admin/compact`) calls that.
- `CompactionStats.streams_folded` reports the fold pass beside the terminal
  `streams_compacted` count.
- The "Out of Scope" line and the "deferred" consistency finding above describe the
  Phase 1–2 increment only; Phase 3 is implemented, gated on
  `EVENT_STREAM_RETENTION_DAYS` and the strict `> 200` old-pre-snapshot-event threshold.
- Safeguard delivered: `packages/backend/tests/event_compaction.rs` proves folded-stream
  replay equality with full replay and measures the retention/threshold gates.
