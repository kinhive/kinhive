# User Story 1: Backend Memory Budgets and Regression Guards

## Status

- State: Done
- Readiness: Done (all phases)
- Priority: High

## Story

As a maintainer, I want repeatable memory-budget validation for core backend sync paths, so that regressions are detected early and sync remains stable on constrained machines.

## Scope

- Reconciliation path
- `mirror_state` cursor pagination
- Read-sync apply pipeline
- Watcher scan loop

## Acceptance Criteria

- [x] Deterministic fixtures exist for 10k and 100k-scale scenarios.
- [x] At least two core paths have explicit memory budget checks in CI.
- [x] Baseline artifacts are persisted and diffed in CI runs.
- [x] Regression threshold policy (for example 15 percent over baseline) is documented.

## Delivery Phases

### Phase 1: Scenario and Metrics Definition

- [x] Build synthetic fixture sets:
  - 10k files mostly unchanged
  - 10k files with 20 percent updates
  - 10k files rename-heavy
  - 100k manifest entries with cursor pagination
- [x] Confirm run metrics: peak RSS, runtime, allocator stats (when available).

### Phase 2: Guardrails in Tests

- [x] Add reconciler tests for bounded rename-buffer behavior.
- [x] Add mirror cursor tests that prove flat memory characteristics.
- [x] Add sync-apply retention checks to prevent unbounded vectors.
- [x] Add reusable process-level RSS sampling helper.

### Phase 3: CI Policy

- [x] Add dedicated memory test job on fixed runner class.
- [x] Set initial budgets from captured baseline (see `RECONCILER_10K_RENAME_BUDGET_KB`, `MIRROR_CURSOR_100K_GROWTH_KB`, `RECONCILER_CURSOR_10K_GROWTH_KB` in `memory_budget.rs`).
- [x] Fail build on policy breach (budget tests panic on threshold exceeded).

## Out of Scope

- Nightly deep profiling tools (`massif`, allocator-specific deep traces).

## Related Artifacts

- `docs/07-testing-strategy.md`
- `packages/backend/src/reconciler.rs`
- `packages/backend/src/mirror_state.rs`

## Archive

- archived: 2026-10-28
