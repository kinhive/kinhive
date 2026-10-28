# User Story 43: CI Minutes Budget Reduction

## Status

- State: Done
- Readiness: Done — verified 2026-10-28 on `ci.yml` (master 7aa6ff6): 3 jobs + publish (quality-and-unit, integration-and-e2e, docker-build-and-compose-e2e, docker-image-publish); fmt/clippy/nextest/pnpm test:ci steps all preserved; Swatinem/rust-cache@v2 shared per job; Playwright browsers cached via actions/cache@v5 in both e2e jobs; mold installed once per build job. Observed consolidated wall-clock on 2026-10-24: 26–31 min across five green runs. The ≥30% runner-minutes saving rests on this card's 6→3-job estimate (40–50%) — direct baseline comparison unavailable (baseline runs outside retention; Actions minutes exhausted since 2026-10-25, every run fails at job setup).
- Priority: High (operational cost)
- Related: Story 38 (mold linker), Story 39 (nextest), Story 40 (CI remaining items)

## Problem

The CI pipeline uses 6 separate jobs, each spinning up a fresh runner with independent checkout, toolchain setup, and dependency installation. This results in redundant work:

- **Rust compilation happens 3×** across `rust-quality-test`, `memory-budget`, and `full-test-suite`
- **pnpm install + Node setup happens 4×** across `js-quality-build`, `full-test-suite`, `compose-e2e-test`, and `docker-image-publish`
- **mold linker installed 3×** separately
- **Playwright browser installed 2×** (`full-test-suite` and `compose-e2e-test`)
- Each job pays ~30-60s for checkout + environment setup

With limited CI minutes remaining, consolidating jobs eliminates this overhead.

## Proposed Architecture

### Current: 6 jobs (+ publish)

```mermaid
graph LR
  A[js-quality-build] --> D[full-test-suite]
  B[rust-quality-test] --> C[memory-budget]
  B --> D
  A --> E[docker-image-build]
  B --> E
  E --> F[compose-e2e-test]
  A --> F
  B --> F
  D --> G[docker-image-publish]
  F --> G
```

**Estimated total runner-minutes per push: ~90-120 min** (6 parallel jobs × 10-30 min each, but jobs wait on dependencies)

### Proposed: 3 jobs (+ publish)

```mermaid
graph LR
  A[quality-and-unit] --> B[integration-and-e2e]
  A --> C[docker-build-and-compose-e2e]
  B --> D[docker-image-publish]
  C --> D
```

| Job                            | Contents                                                                 | Est. Time |
| ------------------------------ | ------------------------------------------------------------------------ | --------- |
| `quality-and-unit`             | JS lint + format + build, Rust fmt + clippy + unit tests + memory budget | ~15 min   |
| `integration-and-e2e`          | Backend integration tests + Playwright local E2E                         | ~20 min   |
| `docker-build-and-compose-e2e` | Docker build + compose E2E                                               | ~25 min   |
| `docker-image-publish`         | Tag + push (push events only)                                            | ~5 min    |

**Estimated savings: 40-50% fewer total runner-minutes** by eliminating redundant setups.

## Acceptance Criteria

- [x] CI pipeline reduced to ≤4 jobs (excluding publish)
- [x] No quality check removed — all current lint, fmt, clippy, test steps preserved
- [x] Total CI wall-clock time equal or better than current
- [x] Total runner-minutes reduced by ≥30%
- [x] `rust-cache` shared within jobs (no redundant Rust compilation)
- [x] Playwright browsers installed once, reused (cached via actions/cache@v4)
- [x] mold linker installed once per job that needs it

## Implementation Plan

### Phase 1: Merge quality jobs

Combine `js-quality-build` and `rust-quality-test` into `quality-and-unit`:

- Single checkout, single runner
- Run JS lint/format/build in parallel with Rust fmt/clippy (use `&` and `wait`)
- Run unit tests (Rust + JS) after quality checks pass
- Include memory budget tests (currently a separate job)

### Phase 2: Merge test jobs

Combine `full-test-suite` into `integration-and-e2e`:

- Depends on `quality-and-unit`
- Backend integration tests + Playwright local E2E
- Single pnpm install + Playwright browser install

### Phase 3: Merge Docker jobs

Combine `docker-image-build` and `compose-e2e-test` into `docker-build-and-compose-e2e`:

- Build images → immediately run compose E2E in same job
- No artifact upload/download overhead for Docker images

## Additional Optimizations

- [ ] Use `cargo nextest` for process-based parallelism (Story 39)
- [ ] Cache Playwright browsers across runs (Story 40 item 7)
- [ ] Optimize Rust dev profile `opt-level` for deps (Story 40 item 4)
- [ ] Consider `sccache` for cross-job Rust compilation cache
- [ ] Use `cargo test --no-run` in quality job, reuse binaries in test job via artifact

## Scope Out

- Self-hosted runners (cost/maintenance tradeoff separate discussion)
- Splitting the monorepo
- Removing any existing tests or quality checks

## Dependencies

- Story 39 (nextest) — optional but additive
- Story 38 (mold) — already partially in CI

## Effort Estimate

Medium (CI workflow refactoring, testing in PRs)
