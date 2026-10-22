# User Story 23: Event Stream Compaction and Snapshot-Based Cleanup

## Status

- State: Partial
- Readiness: Phases 1–2 implemented and verified (terminal-state detection + pre-snapshot deletion, idle detector + `POST /api/admin/compact`; unit 101/101, integration 3/3, fmt+clippy clean). Phase 3 (non-terminal snapshot-fold) deferred.
- Priority: Medium (scalability — proactive before event volumes grow)
- Depends on: Story 12 (event sourcing migration — Done)

## Story

As a backend maintainer,
I want event streams to be compacted during idle periods or on demand,
so that the event store does not grow unboundedly without impacting active operations.

## Problem

Event sourcing means we never delete events — the append-only log grows indefinitely. For ticket streams, a fully-revoked ticket will have events like `Issued → EntitlementCreated → EntitlementClaimed → Revoked` that will never be read again once a snapshot exists. The same applies to trust streams for revoked grants.

Current mitigation: projection caches + snapshots already avoid replaying full history on every read. But the underlying event rows and old snapshot versions still consume storage.

## Design

### Trigger Model

Compaction does **NOT** run inline with `emit_strict()`. Instead, it triggers in two scenarios:

#### A. Idle-Period Compaction (Automatic)

Runs when the system detects low activity AND enough time has passed or event volume warrants it:

```
idle_eligible = (last_event > IDLE_THRESHOLD) AND (last_api_request > IDLE_THRESHOLD)
time_eligible = (last_compaction > COMPACTION_INTERVAL_DAYS) OR (new_events_since_last > EVENT_THRESHOLD)
trigger = idle_eligible AND time_eligible
```

| Config                           | Default | Description                                     |
| -------------------------------- | ------- | ----------------------------------------------- |
| `COMPACTION_IDLE_THRESHOLD_SECS` | 120     | Seconds of silence before idle                  |
| `COMPACTION_INTERVAL_DAYS`       | 30      | Min days between automatic compactions          |
| `COMPACTION_EVENT_THRESHOLD`     | 5000    | New events since last compaction to force early |
| `EVENT_STREAM_RETENTION_DAYS`    | 90      | Min age before events are eligible for deletion |

#### B. On-Demand Compaction (API)

Exposed via `POST /api/admin/compact` for manual trigger. Returns stats on streams compacted and events deleted.

```mermaid
flowchart TD
    A["Idle detector / Admin API call"] --> B["Scan all streams with snapshots"]
    B --> C{"For each stream:\nis_compactable()?"}
    C -->|Terminal stream| D["Delete pre-snapshot events\nolder than retention period"]
    C -->|Active stream\nwith excess events| E["Snapshot-fold:\nconsolidate old events\ninto snapshot"]
    C -->|Not eligible| F["Skip"]
    D --> G["Log: stream_id, events_deleted"]
    E --> G
```

### Scope: Terminal-State Streams (Primary)

Compaction targets streams that have reached a terminal state:

1. **Ticket streams** in `Revoked` status (ticket fully revoked, no future transitions)
2. **Ticket streams** in `Expired` status (entitlement expired, never re-issued)
3. **Peer streams** with all grants revoked (`AllGrantsRevoked` as last meaningful event)
4. **Trust streams** with all grants revoked (empty `TrustState`)

For terminal streams, **all** pre-snapshot events older than the retention period are deleted (the snapshot fully represents the final state).

### Non-Terminal Stream Compaction (Secondary)

Active streams can also be compacted non-destructively using **snapshot folding**:

1. Take a snapshot of the current state at the latest event sequence
2. Delete events with `sequence <= snapshot_sequence` AND `created_at < retention_cutoff`
3. The snapshot becomes the new baseline — future replays start from snapshot + remaining events

**Why this is safe**: Reducers are pure `(State, Event) → State` functions. Replaying from `(Snapshot, events_after_snapshot)` produces the same state as replaying all events from the beginning. The snapshot IS the folded state.

**Constraints on non-terminal compaction**:

- Only events older than `EVENT_STREAM_RETENTION_DAYS` (default 90) are eligible
- A snapshot must exist at or after the latest event to be deleted
- Activity-referenced events are preserved (see below)
- Non-terminal compaction runs less aggressively: only streams with >200 pre-snapshot events

```rust
fn is_compactable_non_terminal(stream: &StreamInfo) -> bool {
    stream.has_snapshot
        && stream.pre_snapshot_event_count > 200
        && stream.oldest_pre_snapshot_event_age > retention_days
}
```

### Terminal State Detection

```rust
fn is_terminal_ticket_stream(state: &TicketState) -> bool {
    matches!(state.status, TicketStatus::Revoked | TicketStatus::Expired)
}

fn is_terminal_peer_stream(state: &PeerAccessState) -> bool {
    state.active_grants == 0 && !state.whitelisted
}

fn is_terminal_trust_stream(state: &TrustState) -> bool {
    state.grants.is_empty()
}
```

### Activity Log Preservation

Events referenced by activity log entries are preserved until the activity entry itself expires or is deleted. The compaction query excludes events whose IDs appear in the activity log's reference column.

### Retention Period

- Default: **90 days** from the event's `created_at` timestamp
- Configurable via `EVENT_STREAM_RETENTION_DAYS` environment variable
- Events younger than the retention period are preserved even in terminal streams

### What Must Be Preserved

1. **Recent events**: Any event younger than the retention period
2. **Activity-referenced events**: Preserved until activity entry expires
3. **Snapshots**: Always preserved (they ARE the compacted state)
4. **Post-snapshot events**: Events after the snapshot sequence are always preserved

## Acceptance Criteria

### Phase 1: Terminal State Detection + Compaction Logic

- [ ] `is_terminal_stream(stream_id, state)` function detects terminal states for ticket, peer, and trust streams
- [ ] Unit tests for terminal state detection across all stream types
- [ ] Terminal state is checked against the latest snapshot state, not raw events
- [ ] Compaction deletes pre-snapshot events for terminal streams, excluding activity-referenced events
- [ ] `EVENT_STREAM_RETENTION_DAYS` env var configurable (default: 90)
- [ ] Compaction is logged via `tracing::info!` with stream_id, events_deleted count
- [ ] Compaction runs within a SQLite transaction (atomic delete)

### Phase 2: Idle Trigger + On-Demand API

- [ ] Idle detector tracks last event emission and last API request timestamps
- [ ] Compaction eligible when idle threshold + interval/event-count threshold met
- [ ] `POST /api/admin/compact` triggers compaction immediately, returns stats
- [ ] Compaction does not block normal API traffic (runs in background task)

### Phase 3: Non-Terminal Compaction

- [ ] Snapshot-fold compaction for active streams with >200 old pre-snapshot events
- [ ] Integration test: active stream compacted via snapshot fold, state unchanged
- [ ] Integration test: reducer replay from snapshot produces same state as full replay

### Phase 4: Integration Tests + Spec

- [ ] Test: terminal ticket stream is compacted after retention period
- [ ] Test: active ticket stream is NOT compacted unless it meets non-terminal threshold
- [ ] Test: activity-referenced events are preserved during compaction
- [ ] Test: events newer than retention period are preserved in terminal streams
- [ ] Test: compaction is idempotent (running again after compaction is a no-op)
- [ ] Test: on-demand API returns correct compaction stats
- [ ] Spec annotation: `/// Spec: specs/authorization.md § "Event Compaction"`
- [ ] `specs/authorization.md` updated with compaction behavior section
- [ ] Documentation in `packages/backend/README.md` for config env vars

## Technical Notes

- Terminal stream compaction query: `DELETE FROM events WHERE stream_id = ? AND sequence <= ? AND created_at < datetime('now', '-90 days') AND id NOT IN (SELECT event_id FROM activity WHERE event_id IS NOT NULL)`
- Non-terminal compaction query: same, but only for streams with `pre_snapshot_event_count > 200`
- SQLite `VACUUM` is handled by Story 47 (separate idle task)
- Idle detection should be shared with Story 47's VACUUM idle detector

## Risk Assessment

| Risk                                                           | Severity | Mitigation                                                                                             |
| -------------------------------------------------------------- | -------- | ------------------------------------------------------------------------------------------------------ |
| Data loss from premature compaction                            | High     | Terminal-only deletes events; non-terminal preserves snapshot; 90-day retention; activity preservation |
| Activity log JOIN slows compaction                             | Low      | Activity table is small; indexed by event_id                                                           |
| Snapshot becomes stale after events deleted                    | None     | Snapshot is always up-to-date at compaction time                                                       |
| Edge case: stream transitions out of terminal after compaction | Low      | Events after snapshot are preserved; reducer replays from snapshot                                     |
| Non-terminal compaction produces wrong state                   | Medium   | Snapshot-fold is mathematically equivalent to full replay; integration test verifies                   |

## Dependencies

- Story 12 (event sourcing migration) — Done
- Activity log schema (must have event_id reference column)
- Story 47 (VACUUM) — shares idle detection infrastructure

## Scope Out

- Real-time event stream size limits (backpressure)
- Cross-node event replication compaction
- Database vacuum/optimization (Story 47)
- Archival to external storage (Story 26)
