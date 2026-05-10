# User Story 23: Event Stream Compaction and Snapshot-Based Cleanup

## Status

- State: Draft
- Readiness: Needs design analysis
- Priority: Low (scalability — not urgent until event volumes grow)
- Depends on: Story 12 (event sourcing migration — Done)

## Story

As a backend maintainer,
I want a strategy for compacting historical event streams and cleaning up stale snapshots,
so that the event store does not grow unboundedly as tickets are issued, revoked, and re-issued over time.

## Problem

Event sourcing means we never delete events — the append-only log grows indefinitely. For ticket streams, a fully-revoked ticket will have events like `Issued → EntitlementCreated → EntitlementClaimed → Revoked` that will never be read again once a snapshot exists. The same applies to trust streams for revoked grants.

Current mitigation: projection caches + snapshots already avoid replaying full history on every read. But the underlying event rows and old snapshot versions still consume storage.

## Design Considerations

### What Can Be Compacted

1. **Revoked ticket streams**: Once a ticket is `Revoked` (terminal state), all events prior to the snapshot are historical artifacts. A single snapshot captures the final state.
2. **Expired, never-re-issued tickets**: Same as revoked — terminal state with no future transitions.
3. **Trust streams with all grants revoked**: Empty `TrustState` is the final state.
4. **Sync event streams**: Completed sync cycles can be compacted to a summary.

### What Must Be Preserved

1. **Active ticket streams**: Any ticket in `Pending` or `Claimed` state must retain full history (or at least the latest snapshot + subsequent events).
2. **Activity log references**: Events referenced by the activity feed should not be deleted until the activity feed itself expires.
3. **Audit trail**: Consider whether regulatory or user-trust requirements mandate retaining event history for some period.

### Proposed Approach: Snapshot-Then-Trim

1. **Snapshot threshold**: Already exists — snapshot after N events (currently 100).
2. **Trim policy**: For terminal-state streams, delete events with `sequence <= snapshot_sequence`. The snapshot becomes the authoritative state.
3. **Retention period**: Grace period of **90 days** after terminal state before trimming. Configurable via `EVENT_STREAM_RETENTION_DAYS` environment variable (default: `90`).
4. **Compaction job**: Periodic background task that identifies trimmable streams and deletes old events.

### ~~Alternative: Stream Archival~~ (Extracted → Story 26)

Deferred to [Story 26](./[User-story-26]event-stream-archival.md). Not essential for the core compaction strategy.

## Acceptance Criteria

_To be defined when this story is prioritized._

## Scope Out

- Real-time event stream size limits (backpressure)
- Cross-node event replication compaction
- Database vacuum/optimization (SQLite-specific maintenance)
