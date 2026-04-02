# TODO: Backend Memory Budget Testing

## Why
Core backend components should have predictable memory behavior as dataset size grows. We want to detect regressions early and keep sync operations stable on constrained machines.

## Scope
Focus on memory predictability for:
- Reconciliation planning and execution
- Mirror state loading and cursor pagination
- Read-sync apply pipeline (including tempfs-backed tests)
- Filesystem watcher scan loop

## Principles
- Prefer bounded memory growth where possible.
- Express expected behavior as budgets and growth limits, not absolute single-machine numbers.
- Run memory checks in CI using repeatable workloads.

## Proposed Testing Layers

### 1. Deterministic benchmark-style tests (nightly job)
Use controlled synthetic datasets and assert memory ceilings for each scenario.

Suggested scenarios:
- 10k files, mostly unchanged
- 10k files, 20 percent updated
- 10k files, rename-heavy
- 100k manifest entries with cursor pagination

Measure and record:
- Peak RSS
- Allocation totals (if allocator stats available)
- Runtime

Pass criteria example:
- Reconciler peak memory grows near O(1) per step and below configured cap.
- Cursor flow stays below fixed peak threshold at each batch size.

### 2. Per-component unit/integration memory guards
For core modules, add tests that run representative workloads and assert upper bounds.

Targets:
- reconciler: bounded rename buffer behavior
- mirror_state cursor: memory flatness with large tables
- sync apply: no unbounded vector retention across cycles

### 3. Regression detection in CI
Track baseline memory metrics and fail on significant increase.

Policy example:
- Fail if peak RSS increases more than 15 percent against baseline for same fixture.

## Tooling Options

### Option A (recommended first): process-level RSS sampling
- Run scenario in a dedicated process.
- Sample /proc/self/status VmRSS or use procfs crate.
- Keep assertions coarse and stable.

### Option B: valgrind massif (Linux nightly)
- Heavy but useful for deep analysis.
- Use for scheduled runs, not every PR.

### Option C: jemalloc stats (if enabled)
- Enables allocator-level insights.
- Requires allocator configuration decisions.

## Implementation Plan
1. Add a new backend test module for memory scenarios (feature-gated or ignored by default).
2. Build deterministic fixture generators for large manifest and mirror-state datasets.
3. Add helper to sample peak RSS during test run.
4. Define first budgets for reconciler and mirror cursor.
5. Add CI job that runs memory suite on fixed runner type.
6. Store baseline metrics artifact and compare on each run.

## Risks
- Memory numbers vary across machines and kernels.
- Overly strict thresholds can create flaky CI.

## Mitigations
- Use percent-based thresholds and dedicated runner class.
- Keep memory suite separate from fast unit tests.
- Re-baseline only when intentional architecture changes occur.

## Done When
- At least two core components have enforced memory budgets in CI.
- Memory regression policy is documented and active.
- Results are visible in CI artifacts for trend tracking.
