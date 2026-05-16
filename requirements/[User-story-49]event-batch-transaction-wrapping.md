# User Story 49: Transaction Wrapping for Multi-Event Batches

## Status

- State: Draft
- Readiness: Analysis complete (GGQPA-007), ready for implementation
- Priority: High (production reliability — partial revocation risk)
- Origin: Architecture analysis GGQPA-007 § "Non-atomic multi-event batches"

## Story

As a backend maintainer,
I want multi-event emissions to be wrapped in SQLite transactions,
so that partial failures during batch event writes don't leave the system in an inconsistent state.

## Problem

When `emit_strict()` appends multiple events (e.g., revoking a ticket involves `Revoked` + `WhitelistRemoved` + `SyncStopped`), these are written as individual `INSERT` statements. If the process crashes between events, the stream contains a partial state that the reducer may not handle correctly.

Example: ticket revocation emits 3 events. If only 2 are written before a crash:

- Ticket is marked `Revoked` but whitelist entry still exists → peer retains access

## Design

### SQLite Transaction Wrapper

`emit_strict()` already receives a `&[DomainEvent]` slice. The change is to wrap the `append_events` call in a SQLite transaction:

```rust
pub async fn emit_strict(store: &SqliteTicketStore, events: &[DomainEvent]) -> Result<Vec<StoredEvent>> {
    // All events in a single transaction
    let stored = store.append_events_transactional(events).await?;
    // Refresh projection caches only after successful commit
    for event in &stored {
        store.refresh_projection_cache(event).await?;
    }
    Ok(stored)
}
```

### Implementation

- Add `append_events_transactional()` to `SqliteTicketStore` that wraps multiple inserts in `BEGIN IMMEDIATE ... COMMIT`
- Single-event emissions (the common case) already have implicit transactions
- Projection cache refresh happens after the transaction commits (not inside it)

## Acceptance Criteria

- [ ] `append_events_transactional()` wraps multi-event inserts in a SQLite transaction
- [ ] Transaction rolls back on any insert failure — no partial writes
- [ ] Projection cache refresh only runs after successful commit
- [ ] Existing single-event paths unchanged (no performance regression)
- [ ] Integration test: multi-event batch is atomic (kill-inject test or error injection)
- [ ] All existing tests pass

## Risk Assessment

| Risk                                                    | Severity | Mitigation                                      |
| ------------------------------------------------------- | -------- | ----------------------------------------------- |
| Transaction lock contention increases                   | Low      | Events are small; transactions are fast         |
| Projection cache refresh failure after committed events | Medium   | Cache can be rebuilt from events; not data loss |
| SQLite WAL mode conflicts                               | Low      | WAL supports concurrent reads during writes     |

## Scope Out

- Cross-stream transactions (different stream IDs in one transaction — not needed)
- Distributed transactions (cross-node — different problem)
