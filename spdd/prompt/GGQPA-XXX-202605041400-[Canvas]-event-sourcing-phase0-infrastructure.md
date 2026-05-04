# REASONS Canvas: Event Sourcing Phase 0 — Infrastructure

## Requirement

Add foundational event-sourcing infrastructure to the backend without changing any existing behavior. This establishes:

1. **Event log tables** (`events`, `snapshots`) in the ticket SQLite database via migration.
2. **`EventStore`** struct with `append`, `load_stream`, and snapshot CRUD operations.
3. **`DomainReducer`** trait for pure `(State, Event) → (State, Vec<Effect>)` reducers.
4. **`reduce_batch`** helper for processing event sequences.

No existing handlers, services, or stores are modified. No domain-specific reducers are implemented yet (Phase 1+).

## Environment

- **Runtime**: Rust async (tokio), single-process
- **Persistence**: rusqlite with WAL mode, auto-discovered SQL migrations
- **Existing patterns**: `Arc<Mutex<Connection>>`, `anyhow::Result`, migration files in `src/sql/migrations/`
- **Module boundaries**: Store layer in `src/store/`, domain types in `src/domain/`

## Analysis

See: `spdd/analysis/GGQPA-XXX-202605041200-[Analysis]-event-sourcing-state-machine-reducers.md`

Key decisions:

- No CQRS, no DDD aggregates, no external frameworks
- SQLite-native event log (append-only table, per-stream sequence numbers)
- Pure reducer functions — no IO inside reduce, effects are descriptors
- Batch processing: multiple events in single transaction

## Specification

### Event Log Schema (Migration `0002_event_store.sql`)

```sql
CREATE TABLE IF NOT EXISTS events (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    stream_id   TEXT NOT NULL,
    event_type  TEXT NOT NULL,
    payload     TEXT NOT NULL,
    metadata    TEXT,
    created_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    sequence    INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_events_stream ON events(stream_id, sequence);
CREATE INDEX IF NOT EXISTS idx_events_type ON events(event_type);
CREATE INDEX IF NOT EXISTS idx_events_created ON events(created_at);

CREATE TABLE IF NOT EXISTS snapshots (
    stream_id       TEXT PRIMARY KEY,
    state           TEXT NOT NULL,
    last_sequence   INTEGER NOT NULL,
    created_at      TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);
```

### EventStore (`src/store/event_store.rs`)

```rust
pub struct EventRecord {
    pub stream_id: String,
    pub event_type: String,
    pub payload: String,      // JSON
    pub metadata: Option<String>, // JSON
}

pub struct StoredEvent {
    pub id: i64,
    pub stream_id: String,
    pub event_type: String,
    pub payload: String,
    pub metadata: Option<String>,
    pub created_at: String,
    pub sequence: i64,
}

pub struct Snapshot {
    pub stream_id: String,
    pub state: String,        // JSON
    pub last_sequence: i64,
    pub created_at: String,
}
```

**Methods** (all on `SqliteTicketStore` as extension, sharing the ticket DB connection):

- `append_events(events: &[EventRecord]) → Result<Vec<StoredEvent>>` — Appends events in a single transaction. Auto-assigns per-stream sequence numbers. Returns stored events with IDs and sequences.
- `load_stream(stream_id: &str, after_sequence: Option<i64>) → Result<Vec<StoredEvent>>` — Loads events for a stream, optionally after a given sequence number.
- `save_snapshot(snapshot: &Snapshot) → Result<()>` — Upserts a snapshot (INSERT OR REPLACE).
- `load_snapshot(stream_id: &str) → Result<Option<Snapshot>>` — Loads the latest snapshot for a stream.

### DomainReducer Trait (`src/domain/reducer.rs`)

```rust
pub trait DomainReducer {
    type State;
    type Event;
    type Effect;
    type Error: std::error::Error;

    fn reduce(state: &Self::State, event: &Self::Event) -> ReducerResult<Self::State, Self::Effect, Self::Error>;
}

pub fn reduce_batch<R: DomainReducer>(
    initial_state: &R::State,
    events: &[R::Event],
) -> Result<(R::State, Vec<R::Effect>), R::Error>
where
    R::State: Clone,
{
    // Fold events sequentially, accumulating effects
}
```

## Operations

### New Files

- `packages/backend/src/sql/migrations/0002_event_store.sql`
- `packages/backend/src/store/event_store.rs`
- `packages/backend/src/domain/reducer.rs`

### Modified Files

- `packages/backend/src/store/mod.rs` — add `pub mod event_store;`
- `packages/backend/src/domain/mod.rs` — add `pub mod reducer;`

### No Changes

- No handler, service, or existing store changes
- No AppState changes (EventStore shares the ticket DB via SqliteTicketStore)

## Norms

- Follow existing store patterns: `Arc<Mutex<Connection>>`, `anyhow::Result`, `params![]` macro
- EventStore extends `SqliteTicketStore` (same pattern as `entitlement_store` and `peer_grant_store`)
- Migration auto-discovered by existing `run_migrations()` — just add the SQL file
- DomainReducer trait is sync, pure, no IO — async only at effect execution boundary (Phase 1+)

## Safeguards

- Migration uses `IF NOT EXISTS` for idempotency
- `append_events` uses a transaction for atomicity
- Sequence numbers are per-stream (not global) to avoid contention
- No `unsafe` code
- `reduce` is a pure function — enforced by trait signature (no `&self`, no async)
