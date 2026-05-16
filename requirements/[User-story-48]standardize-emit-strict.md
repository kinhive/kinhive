# User Story 48: Standardize Event Emission on emit_strict

## Status

- State: Draft
- Readiness: Analysis complete (GGQPA-007), ready for implementation
- Priority: High (production reliability — silent data loss risk)
- Origin: Architecture analysis GGQPA-007 § "Critical Issue: Dual Emission Modes"

## Story

As a backend maintainer,
I want all event emission to use `emit_strict()` consistently,
so that no domain state mutation can silently fail.

## Problem

The codebase has two emission modes:

```rust
// emit() — logs failure but caller thinks success
pub async fn emit(store, events) {
    match store.append_events(&records).await {
        Ok(stored) => { /* refresh caches */ }
        Err(err) => { warn!("failed: {err}"); } // ← silent failure
    }
}

// emit_strict() — propagates errors to caller
pub async fn emit_strict(store, events) -> Result<...> {
    let stored = store.append_events(&records).await?; // ← fails loud
    // ...
}
```

`emit()` is used for activity logging and some secondary paths. If the event store fails (disk full, SQLite lock contention, corruption), these mutations are silently dropped while the caller proceeds as if nothing happened.

## Design

### Audit and Migrate

1. Find all `emit()` call sites
2. For each, determine if silent failure is truly acceptable:
   - **Activity events**: Losing activity logs is annoying but not data-corrupting → keep `emit()` but rename to `emit_best_effort()` for clarity
   - **Domain state mutations**: Must use `emit_strict()` — no exceptions
3. If any `emit()` call site emits domain events (peer, ticket, trust), migrate to `emit_strict()`

### Rename for Clarity

- `emit()` → `emit_best_effort()` — makes the "silent failure" contract explicit
- `emit_strict()` → keep as-is (already clear)
- All new event emission must use `emit_strict()` by default

## Acceptance Criteria

- [ ] All domain state event emissions use `emit_strict()`
- [ ] `emit()` renamed to `emit_best_effort()` with doc comment explaining silent failure contract
- [ ] `emit_best_effort()` only used for non-critical paths (activity logging)
- [ ] No new `emit_best_effort()` usage without explicit justification comment
- [ ] Clippy clean, all tests pass
- [ ] `emit_best_effort()` documented in `packages/backend/README.md` event sourcing section

## Risk Assessment

| Risk                                              | Severity | Mitigation                                       |
| ------------------------------------------------- | -------- | ------------------------------------------------ |
| Migrating emit→emit_strict surfaces hidden errors | Medium   | Good — finding these is the point; fix each one  |
| Activity logging starts failing loudly            | Low      | Keep best-effort for activity; it's non-critical |

## Scope Out

- Retry logic for transient failures (separate concern)
- Event batching/queuing (separate optimization)
