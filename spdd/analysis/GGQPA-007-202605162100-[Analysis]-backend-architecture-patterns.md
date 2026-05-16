# SPDD Analysis: Backend Architecture Patterns and Structural Health

- **ID**: GGQPA-007
- **Date**: 2026-05-16
- **Scope**: `packages/backend/src/` — full architectural scan
- **Category**: Architecture review, pattern inventory, improvement roadmap

## Executive Summary

The Rust backend employs a **well-structured event-sourcing architecture** with clean layer separation. All critical state mutations flow through domain events → event store → projection caches. The codebase demonstrates strong adherence to domain-driven design, with pure reducer functions driving state transitions.

**Architecture Grade: B+** — solid foundations with targeted improvement opportunities.

## Layer Architecture

```mermaid
graph TB
    subgraph "HTTP Layer"
        H["handlers/<br/>peer_api, shares, tickets,<br/>entitlements, invites,<br/>join_pipeline, meta"]
    end
    subgraph "Service Layer"
        S["services/<br/>peer_service, share_service,<br/>invite_service"]
    end
    subgraph "Domain Layer"
        D["domain/<br/>reducers, events, policies,<br/>space, invite"]
    end
    subgraph "Store Layer"
        ST["store/<br/>event_store, ticket_store,<br/>projection_cache, mirror_state,<br/>activity, content_providers"]
    end
    subgraph "Infrastructure"
        I["fs/ sync/ protocol/<br/>auth, blob_auth, config"]
    end

    H --> S
    S --> D
    S --> ST
    ST --> D
    S --> I
    H -.->|"some direct access ⚠"| ST

    style H fill:#e1f5fe
    style S fill:#f3e5f5
    style D fill:#e8f5e9
    style ST fill:#fff3e0
    style I fill:#fce4ec
```

### Boundary Assessment

| Layer             | Status   | Notes                                                 |
| ----------------- | -------- | ----------------------------------------------------- |
| Handler → Service | ✅ Clean | Handlers are thin Axum adapters                       |
| Service → Domain  | ✅ Clean | Services use reducers and emit events                 |
| Service → Store   | ⚠ Mixed  | Services call `projected_*()` directly                |
| Handler → Store   | ⚠ Leaky  | `ticket_revoke`, `join_pipeline` bypass service layer |
| Domain (pure)     | ✅ Clean | No I/O, no infrastructure dependencies                |

## Design Patterns Found

### Behavioral Patterns

| Pattern              | Location                                     | Quality                    |
| -------------------- | -------------------------------------------- | -------------------------- |
| **Event Sourcing**   | `event_store`, `event_emitter`, all reducers | ✅ Core architecture       |
| **CQRS**             | Events (write) vs projection caches (read)   | ✅ Clean separation        |
| **State Machine**    | `DomainReducer` trait — 4 implementations    | ✅ Pure, testable          |
| **Observer/Watcher** | `fs/watcher.rs` (notify crate)               | ✅ Solid                   |
| **Strategy**         | `ConflictResolveStrategy` enum               | ✅ Clean                   |
| **Command**          | `FsApplyWork` / `SyncAction`                 | ✅ Side-effect descriptors |
| **Template Method**  | `join_pipeline` decomposed steps             | ✅ Good                    |

### Structural Patterns

| Pattern        | Location                                  | Quality             |
| -------------- | ----------------------------------------- | ------------------- |
| **Adapter**    | HTTP handlers wrap services               | ✅ Thin             |
| **Facade**     | `lib.rs` re-exports                       | ✅ Convenience API  |
| **Proxy**      | `AuthHook` intercepts connections         | ✅ Clean            |
| **Newtype**    | `ShareId([u8; 32])` in blob_auth          | ✅ Memory-efficient |
| **Repository** | MISSING — services access caches directly | ⚠ Gap               |

### Concurrency Patterns

| Pattern                    | Location                             | Quality              |
| -------------------------- | ------------------------------------ | -------------------- |
| **Actor Model** (implicit) | 1 task per document (watcher + sync) | ✅ No contention     |
| **Sharded Lock**           | `BlobShareIndex` (16 shards)         | ✅ Low contention    |
| **Message Passing**        | `DomainEvent` enums                  | ✅ Clean             |
| **Task Lifecycle**         | `ReadSyncManager`, `WatcherManager`  | ✅ Clean spawn/abort |

### Rust-Specific Patterns

| Pattern               | Location                               | Quality                |
| --------------------- | -------------------------------------- | ---------------------- |
| **Typestate**         | `TicketStatus` lifecycle enforcement   | ✅ Compile-time safety |
| **Error Chain**       | `anyhow::Result` + `AppError`          | ✅ Good ergonomics     |
| **RAII**              | Tokio task handles, SQLite connections | ✅ Automatic cleanup   |
| **`#[serde(other)]`** | All event enums for forward compat     | ✅ Extensible          |

## Event Sourcing Consistency

### Emission Modes

| Mode            | Usage                                  | Risk                 |
| --------------- | -------------------------------------- | -------------------- |
| `emit_strict()` | Critical paths (revoke, grant, create) | ✅ Propagates errors |
| `emit()`        | Secondary paths (activity, progress)   | ⚠ Silent failures    |

### Critical Issue: Dual Emission Modes

`emit()` logs failures but doesn't propagate them:

```rust
pub async fn emit(store, events) {
    match store.append_events(&records).await {
        Ok(stored) => { /* refresh caches silently */ }
        Err(err) => { warn!("failed: {err}"); } // ← caller thinks success
    }
}
```

**Recommendation**: Audit all `emit()` call sites. Convert activity/progress events to `emit_strict()` or document why silent failure is acceptable.

## Module Size and Cohesion

| Module                          | LOC  | Complexity | Cohesion | Action                            |
| ------------------------------- | ---- | ---------- | -------- | --------------------------------- |
| `ticket_store.rs`               | ~800 | High       | Medium   | **Split**: repository + migration |
| `reconciler.rs`                 | ~800 | High       | High     | Monitor                           |
| `handlers/shares.rs`            | ~700 | Medium     | High     | OK                                |
| `handlers/peer_api.rs`          | ~600 | Medium     | High     | OK                                |
| `fs/watcher.rs`                 | ~600 | High       | High     | Monitor                           |
| `projection_cache.rs`           | ~500 | Medium     | Low      | **Refactor**: abstraction layer   |
| `services/share_service.rs`     | ~500 | Medium     | High     | OK                                |
| `protocol/entitlement_claim.rs` | ~500 | Medium     | High     | OK                                |

## Critical Gaps

### Priority 1: Production Reliability

| Gap                            | Risk                        | Fix                     | Story    |
| ------------------------------ | --------------------------- | ----------------------- | -------- |
| Event log grows unbounded      | Projection rebuild degrades | Event compaction        | Story 23 |
| Mixed `emit()`/`emit_strict()` | Silent data loss            | Standardize on strict   | New      |
| Non-atomic multi-event batches | Partial revocations         | DB transaction wrapping | New      |

### Priority 2: Maintainability

| Gap                                       | Risk                                     | Fix                            | Story |
| ----------------------------------------- | ---------------------------------------- | ------------------------------ | ----- |
| Services access projection cache directly | Infrastructure leaks into business logic | Extract repository abstraction | New   |
| Revocation logic scattered                | Inconsistent event emission              | Consolidate to service layer   | New   |
| No event schema versioning                | Forward compatibility breaks             | Add version field              | New   |

### Priority 3: Nice-to-Have

| Gap                                    | Risk                            | Fix                      | Story |
| -------------------------------------- | ------------------------------- | ------------------------ | ----- |
| Mirror state accessed directly by sync | Coupling                        | Extract repository       | New   |
| Reconciler is procedural               | Hard to test intermediate steps | State machine extraction | New   |
| Conflict records accumulate            | Unbounded storage               | TTL-based cleanup        | New   |

## Dependency Health

- ✅ No circular dependencies
- ✅ Clean downward dependency direction
- ✅ Domain layer is pure (no I/O)
- ⚠ `join_pipeline.rs` → `ticket_store` directly (should go through service)
- ⚠ `handlers/tickets.rs` builds event lists (should be in service)
- ⚠ `sync/` → `mirror_state` directly (acceptable, could abstract)

## Improvement Roadmap

```mermaid
gantt
    title Backend Architecture Improvements
    dateFormat YYYY-MM-DD
    section P1: Reliability
    Event compaction (Story 23)        :p1a, 2026-06-01, 14d
    Standardize emit_strict            :p1b, 2026-06-01, 7d
    Transaction wrapping               :p1c, after p1b, 7d
    section P2: Maintainability
    Repository abstraction             :p2a, after p1c, 14d
    Revocation consolidation           :p2b, after p1c, 10d
    Event versioning                   :p2c, after p2a, 14d
    section P3: Polish
    Mirror repository                  :p3a, after p2c, 7d
    Conflict cleanup                   :p3b, after p2c, 7d
```

## Conclusion

The backend has strong architectural foundations. The event-sourcing pipeline is well-implemented with pure reducers, the layer boundaries are mostly clean, and concurrency is handled carefully with minimal contention. Key improvements are: event compaction (already tracked as Story 23), emission consistency, and repository abstractions to reduce infrastructure coupling in the service layer.
