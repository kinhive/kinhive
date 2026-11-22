# REASONS Canvas: Event Sourcing Phases 1–4 — Domain Reducers & Dual-Write

## Requirement

Implement domain-specific reducers for all three event streams (Ticket, Peer, Sync) and wire dual-write event emission into every existing mutation path. Builds on Phase 0 infrastructure.

### Phases

1. **Phase 1 — Ticket Reducer**: Pure state machine for ticket lifecycle (Pending → Claimed/Revoked/Expired), with effects for cascade operations and Cedar policy updates.
2. **Phase 2 — Peer Reducer**: Access state tracking (grants, whitelist, trust) with effects for sync-stop and whitelist cleanup.
3. **Phase 3 — Sync Reducer**: Sync lifecycle (Idle → Watching/ReadSyncing/Bidirectional → Stopped) with activity recording effects.
4. **Phase 4 — Dual-Write Bridge**: Unified `DomainEvent` envelope, `event_emitter` module, and non-fatal event emission wired into all mutation paths.

## Environment

- **Runtime**: Rust async (tokio), single-process
- **Persistence**: rusqlite + event_store (Phase 0)
- **Existing patterns**: Services own mutations, handlers are thin adapters
- **Module boundaries**: Domain reducers in `src/domain/`, emission in mutation call sites

## Analysis

See: `spdd/analysis/GGQPA-XXX-202605041200-[Analysis]-event-sourcing-state-machine-reducers.md`

### Key Decisions

- **Dual-write, not event-first**: Existing CRUD mutations remain authoritative. Event emission is non-fatal (logged via `tracing::warn`, not propagated).
- **Pure reducers**: No IO inside `reduce()`. Side effects are descriptors (`Effect` enums) returned alongside new state.
- **No executor yet**: Effects are emitted as events; the actual executor that runs effects will come in a future phase.
- **Unified envelope**: `DomainEvent` wraps `TicketEvent`, `PeerEvent`, `SyncEvent` with `stream_id()`, `event_type()`, `payload_json()` methods.

## Specification

### Ticket Reducer (`domain/ticket_reducer.rs`)

**States**: `Pending{use_count, max_uses, entitlement_count}`, `Claimed{use_count, max_uses}`, `Revoked`, `Expired`

**Events**: `Issued`, `EntitlementCreated`, `EntitlementClaimed`, `ConsumerBound`, `ConstraintsUpdated`, `Revoked`, `Expired`, `ReIssued`

**Effects**: `CascadeRevokeEntitlements`, `RecordActivity`, `UpdateCedarPolicy`

**Terminal states**: `Revoked` (rejects all), `Expired` (allows only `ReIssued`), `Claimed` (allows only `ReIssued`)

### Peer Reducer (`domain/peer_reducer.rs`)

**State**: `PeerAccessState{active_grants, whitelisted, trusted}`

**Events**: `GrantCreated`, `GrantRevoked`, `AllGrantsRevoked`, `Whitelisted`, `WhitelistRevoked`, `TrustAdded`, `TrustRemoved`

**Effects**: `StopSync`, `RemoveFromWhitelist`, `RecordActivity`

**Invariant**: When `active_grants` reaches 0, `whitelisted` becomes false and `RemoveFromWhitelist` effect is emitted.

### Sync Reducer (`domain/sync_reducer.rs`)

**States**: `Idle`, `Watching`, `ReadSyncing{processed_items, total_items}`, `Bidirectional`, `Stopped`

**Events**: `WatcherStarted`, `WatcherStopped`, `ReadSyncStarted`, `ReadSyncStopped`, `ProgressUpdated`, `AllStopped`

**Terminal state**: `Stopped` (rejects all events)

**Idle tolerance**: Stop events in Idle are no-ops (not errors).

### Domain Event Envelope (`domain/events.rs`)

```rust
pub enum DomainEvent {
    Ticket { ticket_id: String, event: TicketEvent },
    Peer { node_id: String, event: PeerEvent },
    Sync { share_id: String, event: SyncEvent },
}
```

Methods: `stream_id()` → `"ticket:{id}"` / `"peer:{id}"` / `"sync:{id}"`, `event_type()`, `payload_json()`

### Event Emitter (`domain/event_emitter.rs`)

- `emit(store, events)`: batch append to event log, non-fatal
- `emit_one(store, event)`: single event convenience
- `ticket_event()`, `peer_event()`, `sync_event()`: builder helpers
- `load_stream()`: convenience wrapper for replay

### Mutation Paths Wired

| #   | Location                                     | Events Emitted                          |
| --- | -------------------------------------------- | --------------------------------------- |
| 1   | `share_service::issue_ticket()`              | `Issued` + N × `EntitlementCreated`     |
| 2   | `share_service::remove_share()`              | N × `Revoked` (for pending tickets)     |
| 3   | `tickets::ticket_revoke()`                   | `Revoked` + cascade grant revocations   |
| 4   | `tickets::ticket_update_constraints()`       | `ConstraintsUpdated`                    |
| 5   | `join_pipeline::record_peer_grants()`        | N × `GrantCreated`                      |
| 6   | `join_pipeline::consume_local_ticket()`      | `ConsumerBound`                         |
| 7   | `join_pipeline::finalize_join()`             | `EntitlementClaimed`                    |
| 8   | `peer_service::revoke_peer()`                | N × `GrantRevoked` + `AllGrantsRevoked` |
| 9   | `peer_service::revoke_peer_share()`          | `GrantRevoked`                          |
| 10  | `peer_service::enforce_authorization_once()` | N × `GrantRevoked`                      |

## Norms

- Backend norms: `spdd/template/backend-norms.md`
- Global safeguards: `spdd/template/global-safeguards.md`

## Safeguards

- All reducers are pure functions — no IO, fully deterministic
- Event emission failures are non-fatal (logged, not propagated)
- Existing mutation behavior unchanged — dual-write is additive only
- 40 unit tests cover all state transitions, batch processing, terminal state rejection
- Tests linked to living specs via `/// Spec:` annotations
