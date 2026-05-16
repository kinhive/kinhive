# User Story 23: Event Stream Compaction and Snapshot-Based Cleanup

## Status

- State: Ready
- Readiness: Design finalized, acceptance criteria defined, ready for implementation
- Priority: Medium (scalability — proactive before event volumes grow)
- Depends on: Story 12 (event sourcing migration — Done)

## Story

As a backend maintainer,
I want terminal-state event streams to be compacted after a retention period,
so that the event store does not grow unboundedly as tickets are issued, revoked, and re-issued over time.

## Problem

Event sourcing means we never delete events — the append-only log grows indefinitely. For ticket streams, a fully-revoked ticket will have events like `Issued → EntitlementCreated → EntitlementClaimed → Revoked` that will never be read again once a snapshot exists. The same applies to trust streams for revoked grants.

Current mitigation: projection caches + snapshots already avoid replaying full history on every read. But the underlying event rows and old snapshot versions still consume storage.

## Design

### Scope: Terminal-State Streams Only

Compaction targets **only** streams that have reached a terminal state:

1. **Ticket streams** in `Revoked` status (ticket fully revoked, no future transitions)
2. **Ticket streams** in `Expired` status (entitlement expired, never re-issued)
3. **Peer streams** with all grants revoked (`AllGrantsRevoked` as last meaningful event)
4. **Trust streams** with all grants revoked (empty `TrustState`)

Active streams (tickets in `Pending`/`Claimed` state, peers with active grants, trust streams with live grants) are **never** compacted.

### Trigger: On Snapshot Creation

Compaction runs as a post-step of snapshot creation. When the snapshot threshold is hit (currently 100 events) and a new snapshot is saved:

1. Check if the stream is in a terminal state
2. If terminal AND the oldest pre-snapshot event is older than the retention period → compact
3. Delete events with `sequence <= snapshot_sequence` for that stream

This avoids a separate background task and ensures compaction is naturally tied to the event lifecycle.

```mermaid
flowchart TD
    A["emit_strict() appends event"] --> B{"events since last snapshot ≥ threshold?"}
    B -->|no| Done["done"]
    B -->|yes| C["save_snapshot(stream_id, state, sequence)"]
    C --> D{"stream in terminal state?"}
    D -->|no| Done
    D -->|yes| E{"oldest pre-snapshot event > 90 days?"}
    E -->|no| Done
    E -->|yes| F["DELETE events WHERE stream_id = ? AND sequence ≤ snapshot_sequence\nAND NOT referenced by activity log"]
    F --> Done
```

### Retention Period

- Default: **90 days** from the event's `created_at` timestamp
- Configurable via `EVENT_STREAM_RETENTION_DAYS` environment variable
- Events younger than the retention period are preserved even in terminal streams

### Activity Log Preservation

Events referenced by activity log entries are preserved until the activity entry itself expires or is deleted. The compaction query excludes events whose IDs appear in the activity log's reference column.

Implementation: join against activity table to find referenced event IDs, exclude them from the DELETE.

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

### What Must Be Preserved

1. **Active streams**: Never compacted — full event history retained
2. **Activity-referenced events**: Preserved until activity entry expires
3. **Snapshots**: Always preserved (they ARE the compacted state)
4. **Post-snapshot events**: Events after the snapshot sequence are always preserved

### ~~Alternative: Stream Archival~~ (Extracted → Story 26)

Deferred to [Story 26](./[User-story-26]event-stream-archival.md). Not essential for the core compaction strategy.

## Acceptance Criteria

### Phase 1: Terminal State Detection

- [ ] `is_terminal_stream(stream_id, state)` function detects terminal states for ticket, peer, and trust streams
- [ ] Unit tests for terminal state detection across all stream types
- [ ] Terminal state is checked against the latest snapshot state, not raw events

### Phase 2: Compaction Logic

- [ ] After saving a snapshot, check if the stream is terminal + retention period exceeded
- [ ] Delete pre-snapshot events for qualifying streams, excluding activity-referenced events
- [ ] `EVENT_STREAM_RETENTION_DAYS` env var configurable (default: 90)
- [ ] Compaction is logged via `tracing::info!` with stream_id, events_deleted count
- [ ] Compaction runs within a SQLite transaction (atomic delete)

### Phase 3: Integration Tests

- [ ] Test: terminal ticket stream is compacted after retention period
- [ ] Test: active ticket stream is NOT compacted even with many events
- [ ] Test: activity-referenced events are preserved during compaction
- [ ] Test: events newer than retention period are preserved in terminal streams
- [ ] Test: compaction is idempotent (running again after compaction is a no-op)
- [ ] Spec annotation: `/// Spec: specs/authorization.md § "Event Compaction"`

### Phase 4: Spec + Observability

- [ ] `specs/authorization.md` updated with compaction behavior section
- [ ] Metrics/logging: count of compacted events per compaction run
- [ ] Documentation in `packages/backend/README.md` for `EVENT_STREAM_RETENTION_DAYS`

## Technical Notes

- Compaction DELETE query: `DELETE FROM events WHERE stream_id = ? AND sequence <= ? AND created_at < datetime('now', '-90 days') AND id NOT IN (SELECT event_id FROM activity WHERE event_id IS NOT NULL)`
- SQLite `VACUUM` is NOT run automatically (can be expensive); users can run it manually if storage is a concern
- Snapshot threshold (100 events) means compaction eligibility is checked at most once per 100 events per stream
- For streams that reach terminal state with <100 events total, compaction will trigger at the next snapshot boundary (which may be forced by a final snapshot on terminal transition)

## Risk Assessment

| Risk                                                           | Severity | Mitigation                                                         |
| -------------------------------------------------------------- | -------- | ------------------------------------------------------------------ |
| Data loss from premature compaction                            | High     | Terminal-only + 90-day retention + activity preservation           |
| Activity log JOIN slows compaction                             | Low      | Activity table is small; indexed by event_id                       |
| Snapshot becomes stale after events deleted                    | None     | Snapshot is always up-to-date at compaction time                   |
| Edge case: stream transitions out of terminal after compaction | Low      | Events after snapshot are preserved; reducer replays from snapshot |

## Dependencies

- Story 12 (event sourcing migration) — Done
- Activity log schema (must have event_id reference column)

## Scope Out

- Real-time event stream size limits (backpressure)
- Cross-node event replication compaction
- Database vacuum/optimization (SQLite-specific maintenance)
- Active stream compaction (explicitly excluded)
- Archival to external storage (Story 26)
