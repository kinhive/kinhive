# User Story 50: Repository Abstraction for Projection Caches

## Status

- State: Draft
- Readiness: Analysis complete (GGQPA-007), needs design finalization
- Priority: Medium (maintainability — infrastructure coupling)
- Origin: Architecture analysis GGQPA-007 § "Repository pattern MISSING"

## Story

As a backend developer,
I want services to access projection caches through repository abstractions,
so that infrastructure details (SQLite, caching) don't leak into business logic.

## Problem

Services currently call projection cache methods directly on `SqliteTicketStore`:

```rust
// In share_service.rs
state.ticket_store.projected_peer_grants_for_share(&share_id)
state.ticket_store.load_trust_state_cache(&stream_id)
state.ticket_store.list_trust_grants_from(granter)
```

This couples service-layer business logic to the concrete SQLite implementation. The `SqliteTicketStore` type has grown to ~800 LOC because it serves double duty as event store AND projection query surface.

## Design

### Repository Traits

Extract read-only query interfaces that services depend on:

```rust
// In src/domain/ or src/store/
trait PeerRepository {
    async fn grants_for_share(&self, share_id: &str) -> Result<Vec<PeerGrant>>;
    async fn peer_access_state(&self, stream_id: &str) -> Result<Option<PeerAccessState>>;
}

trait TrustRepository {
    async fn trust_state(&self, stream_id: &str) -> Result<Option<TrustState>>;
    async fn grants_from(&self, granter: &str) -> Result<Vec<(String, TrustState)>>;
    async fn all_trust_rows(&self) -> Result<Vec<TrustStateCacheRow>>;
}

trait TicketRepository {
    async fn ticket_state(&self, ticket_id: &str) -> Result<Option<TicketState>>;
    async fn issued_tickets(&self) -> Result<Vec<ProjectedTicket>>;
}
```

`SqliteTicketStore` implements all traits. Services depend on trait bounds, not the concrete type.

### Migration Path

1. Define traits in `src/store/` (or `src/domain/` for pure query interfaces)
2. Implement traits on `SqliteTicketStore`
3. Update services to use `impl PeerRepository` bounds instead of `SqliteTicketStore`
4. Keep `AppState` holding the concrete type (traits are for service signatures)

### Not a Rewrite

This is a **refactoring** — no behavior change, no new modules. Just extracting interfaces from existing code.

## Acceptance Criteria

- [ ] `PeerRepository`, `TrustRepository`, `TicketRepository` traits defined
- [ ] `SqliteTicketStore` implements all repository traits
- [ ] At least one service (`trust_service`) migrated to use trait bounds
- [ ] Existing tests pass without modification
- [ ] No performance regression (same underlying calls)

## Risk Assessment

| Risk                                           | Severity | Mitigation                                                 |
| ---------------------------------------------- | -------- | ---------------------------------------------------------- |
| Over-abstraction makes code harder to navigate | Medium   | Keep traits thin; only extract what services actually call |
| Trait object overhead                          | None     | Use `impl Trait` bounds, not `dyn` — zero-cost             |
| Migration touches many files                   | Low      | Incremental migration; one service at a time               |

## Scope Out

- Mock implementations for unit testing (future benefit, not required now)
- Splitting `SqliteTicketStore` into separate modules (Story 23 may drive this naturally)
- Mirror state repository (separate concern, lower priority per GGQPA-007)
