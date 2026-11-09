# Analysis: Event Sourcing with State Machine Reducers

## Status

- State: Analysis complete (supersedes initial event-sourcing roadmap)
- Execution: Not started
- Priority: Medium-High (foundational architecture decision)
- Depends on: None (can start incrementally)

## Summary

Adopt a lightweight, custom event-sourcing system built on:

1. **Append-only event log** in SQLite (single table, no framework).
2. **State machine reducers** inspired by XState's `(state, event) → state` model — pure functions that take current state + event and return new state + effects.
3. **Snapshot-based projections** for fast reads — existing SQLite tables become materialized views rebuilt from events.
4. **No CQRS or DDD enforcement** — single-database, single-process model. Command and query use the same SQLite connection.
5. **Batch-optimized** — events arrive in batches (join, sync discovery, share creation) and the reducer processes them transactionally.

## Design Principles

### Why State Machine Reducers (Not Raw Event Handlers)

XState's core insight: state transitions are **explicit, finite, and testable**. A reducer like:

```
(TicketState::Pending, Event::AllEntitlementsConsumed) → TicketState::Claimed
(TicketState::Pending, Event::ManualRevoke)            → TicketState::Revoked
(TicketState::Claimed, Event::ReIssue)                 → TicketState::Pending  // future: story 4 analysis
(TicketState::Revoked, Event::ReIssue)                 → Error (terminal state)
```

...is trivially testable, generates state diagrams automatically, and makes illegal transitions unrepresentable.

### Why Not XState Itself

XState is a JavaScript/TypeScript library. The backend is Rust. The **pattern** is what we want, not the library:

- `(State, Event) → (State, Vec<Effect>)` as a pure function
- State is an enum (or struct with enum discriminant)
- Effects are side-effect descriptors (not executed inside the reducer)
- The "interpreter" executes effects after the reducer returns

### Why Not CQRS

CQRS adds a write-model/read-model split that creates operational complexity (eventual consistency, separate projections, dual schemas). Our requirements don't need it:

- Single-node SQLite database — no distributed reads
- Event volume is low (app-local events + connected peer events)
- Queries can read projected tables directly, rebuilt from events on startup or lazily
- No need for separate "command" vs "query" API endpoints

### Why Not DDD Aggregates

Strict aggregate boundaries don't map well to our domain:

- Share-join touches ticket store, peer grants, sync manager, watcher, and mirror state
- Ticket revocation cascades across entitlements, grants, and sync tasks
- These cross-cutting operations are the norm, not the exception

Instead: **domain reducers** scoped to logical areas (ticket lifecycle, peer access, sync state) that can compose effects.

## Architecture

```mermaid
flowchart TD
    subgraph "Write Path"
        API[API Handler] -->|command| R[Domain Reducer]
        R -->|pure function| S["(new_state, effects)"]
        S --> EW[Event Writer]
        EW -->|append| EL[(Event Log)]
        S --> EX[Effect Executor]
        EX -->|update| PT[(Projected Tables)]
        EX -->|side effects| SE[Sync/Watcher/Auth]
    end

    subgraph "Read Path"
        QR[Query] -->|read| PT
    end

    subgraph "Recovery Path"
        SNAP[(Snapshots)] -->|load| R
        EL -->|replay from snapshot| R
    end
```

### Event Log Schema

```sql
CREATE TABLE events (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    stream_id   TEXT NOT NULL,          -- e.g., "ticket:{ticket_id}", "peer:{node_id}"
    event_type  TEXT NOT NULL,          -- e.g., "TicketIssued", "EntitlementClaimed"
    payload     TEXT NOT NULL,          -- JSON event data
    metadata    TEXT,                   -- JSON: { causation_id, correlation_id, actor }
    created_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    sequence    INTEGER NOT NULL        -- per-stream monotonic sequence number
);

CREATE INDEX idx_events_stream ON events(stream_id, sequence);
CREATE INDEX idx_events_type ON events(event_type);
CREATE INDEX idx_events_created ON events(created_at);
```

### Snapshot Schema

```sql
CREATE TABLE snapshots (
    stream_id       TEXT PRIMARY KEY,
    state           TEXT NOT NULL,      -- JSON serialized state
    last_sequence   INTEGER NOT NULL,   -- event sequence this snapshot includes
    created_at      TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);
```

### Domain Reducer Pattern (Rust)

```rust
/// Pure reducer: (State, Event) → Result<(State, Vec<Effect>)>
///
/// - No IO, no database access, no async
/// - Fully deterministic and testable
/// - Effects are descriptors, not executions
pub trait DomainReducer {
    type State;
    type Event;
    type Effect;
    type Error;

    fn reduce(
        state: &Self::State,
        event: &Self::Event,
    ) -> Result<(Self::State, Vec<Self::Effect>), Self::Error>;
}
```

Example: ticket lifecycle reducer

```rust
enum TicketState { Pending, Claimed, Revoked, Expired }

enum TicketEvent {
    Issued { ticket_id: String, share_id: String, mode: String },
    EntitlementConsumed { entitlement_id: String },
    AllEntitlementsConsumed,
    Revoked,
    Expired,
    ReIssued { new_entitlement_count: u64 },
}

enum TicketEffect {
    CreateEntitlements { count: u64, ticket_id: String },
    GenerateCedarPolicy { entitlement_id: String },
    RecordActivity { kind: String },
    CascadeRevoke { entitlement_ids: Vec<String> },
}

// Pure function — no IO
fn reduce_ticket(
    state: &TicketState,
    event: &TicketEvent,
) -> Result<(TicketState, Vec<TicketEffect>), TicketError> {
    match (state, event) {
        (TicketState::Pending, TicketEvent::Revoked) => Ok((
            TicketState::Revoked,
            vec![
                TicketEffect::CascadeRevoke { .. },
                TicketEffect::RecordActivity { kind: "TicketRevoked".into() },
            ],
        )),
        (TicketState::Claimed, TicketEvent::ReIssued { count }) => Ok((
            TicketState::Pending,
            vec![TicketEffect::CreateEntitlements { count, .. }],
        )),
        (TicketState::Revoked, _) => Err(TicketError::TerminalState),
        // ...
    }
}
```

### Effect Executor

```rust
/// Executes effects produced by reducers.
/// This is the only place with IO/async/database access.
async fn execute_effects(
    state: &AppState,
    effects: Vec<impl Into<DomainEffect>>,
) -> Result<()> {
    for effect in effects {
        match effect.into() {
            DomainEffect::Ticket(TicketEffect::CascadeRevoke { ids }) => {
                // actual database + sync manager calls
            }
            DomainEffect::Ticket(TicketEffect::RecordActivity { kind }) => {
                // actual activity store write
            }
            // ...
        }
    }
    Ok(())
}
```

## Batch Processing

Events come in batches. The system should handle this naturally:

```rust
/// Process a batch of events against a stream's current state.
fn reduce_batch(
    initial_state: &State,
    events: &[Event],
) -> Result<(State, Vec<Effect>)> {
    let mut state = initial_state.clone();
    let mut all_effects = Vec::new();
    for event in events {
        let (new_state, effects) = reduce(&state, event)?;
        state = new_state;
        all_effects.extend(effects);
    }
    Ok((state, all_effects))
}
```

All events in a batch are appended in a single SQLite transaction. Projected tables are updated in the same transaction. Effects (external side effects like sync stop) execute after the transaction commits.

## Snapshot Strategy

Given the expected low event volume (single instance + connected peers), snapshots are an optimization, not a necessity:

- **Snapshot frequency**: Every N events per stream (e.g., every 100) or on explicit checkpoint.
- **Recovery**: Load latest snapshot → replay events since `last_sequence` → current state.
- **Cold start**: If no snapshot, replay all events from stream start (fast for low volumes).
- **Projected tables**: Rebuilt from events on schema migration. For normal operation, kept in sync by the effect executor.

## Testability Benefits

The reducer pattern enables:

1. **Unit tests for state transitions**: Pure function tests with no IO setup.
2. **Automatic state diagram generation**: Enumerate all `(State, Event)` pairs to generate Mermaid diagrams.
3. **Property-based testing**: Verify invariants across random event sequences.
4. **Event replay testing**: Feed production event logs through reducers to reproduce bugs.
5. **Snapshot correctness**: Assert `replay(events) == load_snapshot() + replay(remaining_events)`.

```rust
#[test]
fn ticket_revoke_from_pending_cascades() {
    let state = TicketState::Pending;
    let (new_state, effects) = reduce_ticket(&state, &TicketEvent::Revoked).unwrap();
    assert_eq!(new_state, TicketState::Revoked);
    assert!(effects.iter().any(|e| matches!(e, TicketEffect::CascadeRevoke { .. })));
}

#[test]
fn revoked_ticket_rejects_all_events() {
    let state = TicketState::Revoked;
    assert!(reduce_ticket(&state, &TicketEvent::ReIssued { .. }).is_err());
    assert!(reduce_ticket(&state, &TicketEvent::Revoked).is_err());
}
```

## Incremental Adoption Path

### Phase 0: Infrastructure (Foundation)

1. Add `events` and `snapshots` tables to SQLite schema.
2. Implement `EventStore` trait: `append(stream_id, events)`, `load_stream(stream_id, after_sequence)`.
3. Implement `DomainReducer` trait and `EffectExecutor`.
4. No behavior changes — existing code continues working.

### Phase 1: Ticket Lifecycle (Highest Value)

1. Implement `TicketReducer` with all current ticket states and transitions.
2. Dual-write: existing mutation paths also append events.
3. Add Mermaid diagram generation from reducer definition.
4. Implement ticket re-sharing (story from analysis) using the new reducer.

### Phase 2: Peer Access & Grants

1. Implement `PeerAccessReducer` for grant/revoke lifecycle.
2. Move enforcement cascade from procedural code to reducer effects.
3. Add audit query: "show all access changes for peer X".

### Phase 3: Sync State

1. Implement `SyncReducer` for sync lifecycle phases.
2. Enables: "show sync history for share X", replay-based debugging.

### Phase 4: Cross-Domain Composition

1. Compose reducers: `TicketRevoked` → produces `CascadeRevoke` effect → feeds into `PeerAccessReducer`.
2. Implement compensation events for undo workflows.

## Rejected Alternatives

### `sqlx` + Existing ES Frameworks

- **Why rejected**: Operational complexity of dual connection pools (`rusqlite` + `sqlx`). Framework opinions about aggregates/CQRS don't match our simpler model.

### External Event Bus (Redis Streams, NATS)

- **Why rejected**: Single-node SQLite app. External dependency adds deployment complexity for no benefit at current scale.

### Full CQRS Split

- **Why rejected**: Single database, single process. Read-write split adds eventual consistency concerns without solving any actual problem.

### Raw Event Log Without Reducers

- **Why rejected**: Loses the testability and diagram-generation benefits. Event handlers scattered across modules are harder to reason about than centralized reducers.

## Risks and Mitigations

| Risk                                        | Mitigation                                                                           |
| ------------------------------------------- | ------------------------------------------------------------------------------------ |
| Event schema evolution                      | Use JSON payloads with version field; reducers handle unknown fields gracefully      |
| Transaction size for large batches          | Batch events per transaction, with configurable batch size limit                     |
| Replay performance at scale                 | Snapshots every N events; for our volume this is years away from being a concern     |
| Effect execution failure after event commit | Log failed effects for retry; events are the source of truth, effects are idempotent |
| Dual-write consistency during migration     | Both writes in same SQLite transaction; rollback is atomic                           |

## Related Artifacts

- `spdd/archive/analysis/GGQPA-XXX-202605030940-[Analysis]-event-sourcing-adoption-roadmap.md` (initial analysis, superseded)
- `packages/backend/src/store/` — existing SQLite stores (become projections)
- `packages/backend/src/handlers/tickets.rs` — procedural ticket logic (first migration candidate)
- `packages/backend/src/services/peer_service.rs` — enforcement cascade (migration candidate)
