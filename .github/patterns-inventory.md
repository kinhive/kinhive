# Patterns Inventory

Living, open-ended list of implementation patterns observed in this codebase.

Back to project overview: [README.md](../README.md).

## Scope

- Do not limit entries to any predefined taxonomy.
- Record any recurring implementation pattern that is materially present in code.
- Pattern names are examples, not an exhaustive or exclusive set.

## Found Examples

### Architectural Patterns

- Event Sourcing: all state mutations flow through domain events → event store → projection caches (`emit_strict`, `DomainEvent`, `event_store.rs`).
- CQRS: write path (events) separated from read path (projection caches: `ticket_state_cache`, `peer_state_cache`, `trust_state_cache`).
- Pure Reducer: `DomainReducer` trait — `(State, Event) → (State, Effects)` with no I/O. Four implementations: Ticket, Peer, Sync, Trust.

### Structural Patterns

- Adapter: HTTP handlers wrap services; notify adapter wraps OS filesystem semantics.
- Proxy: web server forwards /api calls to backend; `AuthHook` intercepts iroh connections.
- Facade: `lib.rs` re-exports for convenient external access.
- Newtype: `ShareId([u8; 32])` for compact blob-to-share mapping.

### Behavioral Patterns

- Observer/Watcher: filesystem watcher manager and polling-based listeners.
- Strategy: `ConflictResolveStrategy` enum (keep_local / keep_remote / keep_both).
- Command: `SyncAction` / `FsApplyWork` as side-effect descriptors from reconciler.
- Template Method: `join_pipeline` decomposed into validate → import → sync → trust → consume steps.
- State Machine: ticket lifecycle (Pending → Claimed → Revoked/Expired), sync phases.

### Concurrency Patterns

- Actor Model (implicit): one background task per document (watcher + sync), no shared state.
- Sharded Lock: `BlobShareIndex` uses 16-shard RwLock partitioned by hash byte.
- Task Lifecycle: `ReadSyncManager`, `WatcherManager` — spawn/abort/query per document.

### Frontend Patterns

- Optimistic Update: web mutation policies update cache before server confirmation.
- Cache-aside: fetchCached + query invalidation policies.

### Tooling Patterns

- Auto-Regen Hooks: pre-commit hooks auto-regenerate derived files (OpenAPI spec, requirements dashboard).
- Fallback Strategy: notify watcher falls back to polling on inotify limit.
- Builder: Rust request/endpoint builder flows.

## Maintenance

- Add newly discovered patterns as features evolve.
- Remove items if no longer represented in code.
- Keep this list flexible: new categories can be introduced only when useful for understanding, not as a fixed checklist.
