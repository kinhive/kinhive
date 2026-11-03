# Analysis: Event Stream Compaction and Snapshot-Based Cleanup

## Business Input

Source: `requirements/[User-story-23]event-stream-compaction-and-cleanup.md` (State: Defined, "Design revised (idle/on-demand triggers), acceptance criteria defined, ready for implementation").

- **Goal**: compact event streams during idle periods or on demand so the event store does not grow unboundedly without impacting active operations.
- **In scope**: terminal-state stream detection (ticket/peer/trust), pre-snapshot event deletion under a 90-day retention window, snapshot-fold compaction for active streams with >200 old pre-snapshot events, an idle detector, an on-demand `POST /api/admin/compact` endpoint, integration tests, and spec/doc updates.
- **Out of scope** (per story): real-time event backpressure, cross-node replication compaction, database VACUUM (Story 47), archival to external storage (Story 26).
- **Constraints**: compaction must not block normal API traffic; deletes must be atomic (SQLite transaction); events younger than the retention period are always preserved; activity-referenced events are preserved.

## Linked Work Items

- Story 12 (event sourcing migration) — Done (the `events`/`snapshots` schema this story builds on).
- Story 47 (`sqlite-vacuum-on-idle`) — Draft; shares idle-detection infrastructure with this story.
- Story 26 (`event-stream-archival`) — Deferred; out of scope for this story.
- No GitHub issue; ID assigned `GGQPA-023`.

## Project Fingerprint

- Backend: Rust, axum + rusqlite (SQLite), event-sourced with append-only `events` log, per-stream `snapshots`, and per-stream projection caches. Located in `packages/backend`.
- Entry points: axum handlers (`packages/backend/src/handlers/`), background sync/enforcement loops (`packages/backend/src/services/`).
- Config: `AppConfig::from_env()` in `packages/backend/src/config.rs`, `env_parse::<T>(key).unwrap_or(default)` pattern — this is where new env vars land.
- Persistence: SQLite via `packages/backend/src/sql/migrations/` (0000_init.sql, 0001_trust_state_cache.sql), `schema_migrations` table.
- Tests: cargo-nextest; unit (`--lib`) and integration (`--tests`); test files under `packages/backend/tests/`.

## Relevant Codebase Surface

- `packages/backend/src/sql/migrations/0000_init.sql` — `events` (id, stream_id, event_type, payload, metadata, created_at ISO-8601 text, sequence; unique `(stream_id, sequence)`, indexes on event_type and created_at), `snapshots` (stream_id PK, state JSON, last_sequence, created_at), `ticket_state_cache` / `peer_state_cache` (per-stream projection, last_sequence).
- `packages/backend/src/store/event_store.rs` — `append_events` (per-stream `sequence = MAX+1`, single transaction), `load_stream(after_sequence)`, `save_snapshot` (upsert, one snapshot per stream), `load_snapshot`. This is the module compaction logic extends.
- `packages/backend/src/store/ticket_store.rs` — ticket stream_id format `ticket:ticket-{N}` (line ~206).
- `packages/backend/src/domain/events.rs` — `stream_id()` mapping: `Peer → peer:{node_id}` (line 38); ticket/trust stream ids as below.
- `packages/backend/src/domain/trust_reducer.rs` — trust stream key `trust:{granter_node_id}:{grantee_node_id}` (line 63).
- `packages/backend/src/domain/ticket_reducer.rs` — `TicketState::{Revoked, Expired}` terminal variants; `TicketEvent::{Revoked, Expired, EntitlementRevoked}`.
- `packages/backend/src/domain/peer_reducer.rs` / `trust_reducer.rs` — peer/trust terminal conditions (`AllGrantsRevoked`, `WhitelistRevoked`, `SpaceTrustRevoked`).
- `packages/backend/src/domain/ticket_policy.rs` — `TicketStatus::{Expired, Revoked}` (line 108).
- `packages/backend/src/domain/event_emitter.rs` — `emit_strict` / `emit_one_strict`, the single event-emission point that must NOT be touched by compaction.
- `packages/backend/src/store/activity.rs` — **in-memory** `ActivityStore { events: Vec<ActivityEvent> }` with `max_events` ring truncation (default `STORE_MAX_ACTIVITY_EVENTS=200`); `ActivityEvent` has no `event_id` field (fields: id, kind, message, created_at, share_id, peer_id, ticket_id).
- `packages/backend/src/config.rs` — env-config pattern + `log_effective()` for startup logging.

## Domain Concepts

### Reuse

- `EventStore` (`event_store.rs`) — append/load/snapshot; compaction is a new operation on this surface, not a new store.
- `stream_id` (`events.rs`, `trust_reducer.rs`, `ticket_store.rs`) — the compaction unit of work.
- `TicketStatus` / `TicketState` / `PeerEvent::AllGrantsRevoked` / `TrustEvent` — terminal-state vocabulary already present.
- `AppConfig::from_env` + `env_parse` — the mechanism for `EVENT_STREAM_RETENTION_DAYS`, `COMPACTION_*` vars.
- `emit_strict` — the invariant to preserve (compaction never runs inline with it).

### Extend

- `EventStore` — add `compact_terminal_streams` / `compact_non_terminal` (DELETE with retention + exclusion) and a `compaction` info query.
- `AppConfig` — add compaction tuning fields.
- `snapshots` — already one-per-stream with `last_sequence`; compaction deletes only events `sequence <= snapshot.last_sequence`.

### Introduce

- `CompactionService` / `compaction` module — orchestrates terminal + non-terminal passes, returns `CompactionStats { streams_compacted, events_deleted }`.
- `IdleDetector` — tracks last-event-emission and last-API-request timestamps (see Open Questions; no such tracking exists today).

### Business Rules

- Terminal ticket stream = `TicketStatus::Revoked | Expired` (from the latest snapshot state).
- Terminal peer stream = `active_grants == 0 && !whitelisted` (from latest snapshot state).
- Terminal trust stream = `grants.is_empty()`.
- Retention: delete only events `created_at < now - EVENT_STREAM_RETENTION_DAYS` (default 90).
- Preserve: events `sequence > snapshot.last_sequence`; events younger than retention; activity-referenced events (see gap below).

## Strategic Approach

### Candidates

1. **A — EventStore-level compaction + idle-triggered service (recommended).** Add DELETE queries to `EventStore`, a `CompactionService` that scans streams with snapshots, applies terminal vs non-terminal rules, and a background idle detector plus `POST /api/admin/compact`. Phased: Phase 1 terminal detection + deletion, Phase 2 idle trigger + API, Phase 3 non-terminal snapshot-fold, Phase 4 tests/spec.
2. **B — Snapshot-fold only (no terminal special-casing).** One generic "fold old events into the snapshot" path for all streams. Simpler, but terminal streams never fully reclaim storage (their tail events linger past 90 days until a fold runs).
3. **C — Defer to Story 26 (external archival).** Out of scope; archival moves data elsewhere but does not stop local growth.

### Recommendation

**A**, phased, with Phase 1 + Phase 2 delivered as the first implementation increment (terminal-state compaction + idle/on-demand trigger) and Phase 3 (non-terminal snapshot-fold) as a follow-up. This de-risks the highest-value path (terminal streams, which dominate growth) before adding the mathematically-equivalent-but-riskier folding of active streams.

### Rationale

- The `events` schema already has the exact columns the story's DELETE query needs (`sequence`, `created_at`, `stream_id`), and `snapshots.last_sequence` already marks the fold boundary — no schema change required for the core deletion.
- Terminal-only deletion is the safe subset: the story's own risk table ranks "data loss from premature compaction" as High and its primary mitigation is terminal-only + retention + snapshot preservation.
- Phased delivery matches the story's own Phase 1–4 acceptance structure and keeps each PR reviewable.

## Risks & Gaps

### Technical Risks

- **Data loss from premature compaction** (High) — mitigated by terminal-only eligibility, 90-day retention, `sequence <= snapshot.last_sequence` guard, single SQLite transaction.
- **Concurrency: compaction DELETE vs `append_events`** — the store uses a single `unchecked_transaction` per operation; compaction must run its DELETE in one transaction and never hold it across awaits. Mitigation: one-shot transaction, run in background task.
- **SQLite `DELETE ... NOT IN (SELECT event_id ...)` cost** — see gap below; if the activity exclusion is dropped, the query is a plain indexed range delete (cheap).

### Product Risks

- **Admin endpoint surface** — `POST /api/admin/compact` is a new, unauthenticated-by-default surface; must match existing `/api/admin/*` conventions (if any) or be gated. Verify against existing admin routes.

### Knowledge Gaps

- **Activity-log preservation is unimplementable as specified.** The story's "Activity Log Preservation" section and its compaction query reference `activity.event_id`, but `ActivityStore` is **in-memory** (`Vec<ActivityEvent>`, ring-truncated, default 200) and `ActivityEvent` has **no `event_id` field** (`activity.rs`). There is no persisted `activity` table. The story itself lists "Activity log schema (must have event_id reference column)" as a dependency — that dependency is not satisfied and is not part of this story's scope.
- **"Last API request" timestamp** for the idle detector does not exist anywhere in the codebase today; idle detection has no prior art to reuse (Story 47 is still Draft).
- **Snapshot state JSON shape** — terminal detection reads `snapshots.state` (a JSON string); the exact serde shape per stream type must be confirmed during implementation (ticket vs peer vs trust serializations differ).

### Open Questions

_All resolved in the review thread (2026-10-22):_

1. **Activity-log preservation** — **RESOLVED: dropped.** The activity log is in-memory with no `event_id` reference; there is nothing to preserve.
2. **Idle detector sharing** — **RESOLVED: standalone detector for now**; refactor to share with Story 47 (VACUUM) when that story lands.
3. **Delivery scope** — **RESOLVED: Phases 1–2 first**; Phase 3 (non-terminal snapshot-fold) deferred.

## Ready-for-Canvas Checklist

- [x] Goal unambiguous
- [x] In/out of scope defined
- [x] Concepts mapped to code
- [x] Approach chosen
- [x] Open questions resolved (drop activity preservation, standalone idle detector, Phases 1–2 first — confirmed in the review thread)

## Implementation Outcome — Phase 3 (non-terminal snapshot fold)

Delivered 2026-11-03 on Story issue #155, continuing GGQPA-023.

- `SqliteTicketStore::compact_active_streams` folds old pre-snapshot events of active
  streams into the surviving snapshot in one transaction. Eligibility: the snapshot state
  parses as a non-terminal ticket/peer/trust state AND more than
  `NON_TERMINAL_COMPACTION_MIN_EVENTS` (200) events at or before `snapshot.last_sequence`
  are older than `EVENT_STREAM_RETENTION_DAYS`. Sync streams, unknown prefixes and
  unparseable snapshot JSON are never folded.
- `compact_streams` runs the terminal pass then the fold pass; `run_compaction` (idle loop
  and `POST /api/admin/compact`) uses it, so both triggers exercise Phase 3.
- `CompactionStats` gains `streams_folded` beside `streams_compacted` / `events_deleted`;
  the OpenAPI pair and the zod schema are regenerated from the same change.
- Evidence in `packages/backend/tests/event_compaction.rs`: a 250-event active stream is
  folded, keeps an identical snapshot and replays to the same state on the next append
  (`active_stream_snapshot_fold_preserves_replayed_state`); snapshot-fold replay equals
  full replay across a post-snapshot tail (`snapshot_fold_replay_matches_full_replay`);
  the retention window and the strict `> 200` threshold are measured in
  (`snapshot_fold_respects_retention_and_event_threshold`).
- The open question "delivery scope — Phases 1–2 first" is closed: Phase 3 is no longer
  deferred, so no further increment is pending for this story.
