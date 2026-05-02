# Backend Memory Budget Testing

## Context

- Core backend components should have predictable memory behavior as dataset size grows.
- We need early regression detection to keep sync stable on constrained machines.
- Scope areas: reconciliation, mirror_state cursor pagination, read-sync apply pipeline, and watcher scan loop.

## Phase 1: Define Repeatable Memory Scenarios

- [ ] Create deterministic synthetic fixtures for:
  - 10k files mostly unchanged
  - 10k files with 20 percent updates
  - 10k files rename-heavy
  - 100k manifest entries with cursor pagination
- [ ] Decide primary measurement signals for each run:
  - Peak RSS
  - Allocation totals (when allocator stats are available)
  - Runtime

## Phase 2: Add Component Memory Guards

- [ ] Add reconciler workload tests that assert bounded rename-buffer behavior.
- [ ] Add mirror_state cursor tests that assert memory flatness across large tables.
- [ ] Add sync-apply tests that assert no unbounded vector retention across cycles.
- [ ] Implement process-level RSS sampling helper (preferred first approach).

## Phase 3: CI Regression Detection

- [ ] Add a memory test suite job on a fixed runner class.
- [ ] Define initial budgets for reconciler and mirror cursor paths.
- [ ] Add baseline artifact capture and comparison logic.
- [ ] Fail CI when peak RSS increases more than 15 percent over baseline for the same fixture.

## Notes

- Prefer bounded memory growth targets over single-machine absolute values.
- Keep memory checks in a repeatable environment and avoid flaky strict thresholds.
- Optional deeper analysis later: valgrind massif (nightly) or jemalloc stats if allocator config is adopted.

## Acceptance Criteria

- [ ] At least two core components have enforced memory budgets in CI.
- [ ] Memory regression policy is documented in project docs.
- [ ] CI artifacts expose memory metrics suitable for trend tracking.
