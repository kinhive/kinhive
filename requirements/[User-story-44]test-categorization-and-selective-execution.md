# User Story 44: Test Categorization and Selective Execution

## Status

- State: Implemented
- Readiness: Phase 1-3 shipped. CI multi-stage tiering tracked as deferred (depends on Story 43).
- Priority: Medium (DX improvement)
- Related: Story 43 (CI minutes reduction), Story 39 (nextest adoption)

## Problem

The backend test suite takes 60–90 seconds to run locally. All tests are treated uniformly — there's no way to run "just the fast ones" without knowing individual file names. This slows down the inner development loop when only a small change is being validated.

### Current Test Landscape

| Category                  | Count | Time             | What they test                                                                  |
| ------------------------- | ----- | ---------------- | ------------------------------------------------------------------------------- |
| Unit tests (`--lib`)      | ~86   | <0.2s            | Pure logic: reducers, reconciler, auth, config, watcher coalescing, validation  |
| Integration (lightweight) | ~50   | 0.05–1.2s        | SQLite persistence, event store, projections, entitlements — no Iroh networking |
| Integration (Iroh)        | ~100  | 2–16s per binary | Real Iroh endpoints, QUIC connections, peer discovery, document sync            |
| E2E (Playwright)          | ~5    | 30–60s           | Full stack browser tests                                                        |

The slowest binaries are all Iroh-dependent: `e2e_sync` (16s), `e2e_backend_multi_app` (8s), `api_grants` (7.5s), `api_authorization` (5.8s).

## Business Value

- Faster feedback during development — unit tests in <1s instead of waiting 90s
- CI can run test tiers in parallel with fail-fast (unit → integration → e2e)
- Developers can confidently skip slow tests when working on pure logic changes

## Proposal

### Phase 1: Annotate test categories

Add `#[cfg(feature = "integration")]` or use Rust's `#[ignore]` with a naming convention to categorize:

**Option A: Feature flags** (preferred with nextest)

- `cargo test --lib` — unit tests only (already works)
- `cargo test --test <file>` — specific integration file (already works)
- Add a `Cargo.toml` feature `integration` gating Iroh-dependent test binaries
- `cargo test` runs everything; `cargo test --lib` runs fast path

**Option B: Nextest filter expressions** (if Story 39 is done)

- Tag tests via `#[test_case]` or naming convention (`test_unit_*`, `test_integ_*`)
- `cargo nextest run -E 'test(~unit)' --lib` for fast path
- `cargo nextest run` for full suite

**Option C: Makefile/script aliases** (simplest)

- `pnpm test:backend:fast` → `cargo test --manifest-path packages/backend/Cargo.toml --lib`
- `pnpm test:backend:integ` → `cargo test --manifest-path packages/backend/Cargo.toml --test '*'`
- `pnpm test:backend` → full suite (unchanged)

### Phase 2: CI pipeline tiering

- Stage 1: Unit tests + clippy + fmt (fast, <30s)
- Stage 2: Integration tests (parallel via nextest)
- Stage 3: E2E tests (only if Stage 1+2 pass)
- Fail-fast: cancel later stages if earlier ones fail

### Phase 3: Developer workflow integration

- Update lefthook pre-commit to run only unit tests by default
- Full suite runs in CI or via explicit `pnpm test:backend:full`
- Add `pnpm test:backend:related <file>` to auto-select relevant integration tests

## Acceptance Criteria

- [x] `pnpm test:backend:fast` runs unit tests in <1s (verified: ~1s after warm cache via `cargo nextest run --lib`)
- [x] `pnpm test:backend:integ` runs all integration binaries (`cargo nextest run --tests`)
- [x] `pnpm test:backend` runs full suite (backward compatible)
- [x] Documentation updated in backend README and `.github/copilot-instructions.md`
- [x] lefthook pre-commit runs `pnpm test:backend:fast` on Rust changes (Phase 3)
- [x] `pnpm test:backend:related <file>` auto-selects relevant integration tests (Phase 3)
- [ ] CI pipeline runs test tiers with fail-fast — partially in place (`quality-and-unit` already runs `--lib` then gates `integration-and-e2e`); explicit dependency on Story 43 for full multi-stage tiering.

## Dependencies

- Story 39 (nextest) for Option B
- Story 43 (CI minutes) for Phase 2 synergy (deferred — CI tiering already gates integration+e2e on unit pass)

## Implementation Notes

Phase 1 landed via Option C (script aliases) since Story 39's nextest is already in place:

- `pnpm test:backend:fast` → `cargo nextest run --manifest-path packages/backend/Cargo.toml --lib`
- `pnpm test:backend:integ` → `cargo nextest run --manifest-path packages/backend/Cargo.toml --tests`
- `pnpm test:backend` (unchanged) → `cargo nextest run --manifest-path packages/backend/Cargo.toml`

Cargo's built-in target separation already partitions library tests (`src/`) from
integration binaries (`tests/`), so no source-level annotations or feature flags are
needed. Iroh-dependent tests live exclusively in integration binaries today, so
`--lib` already gives the fast path the spec calls for.

Phase 3 added:

- `pnpm test:backend:related <file>` → `bash scripts/test-backend-related.sh <file>`
  - Always runs `--lib` (unit tests) as a fast gate
  - If the file is in `tests/`, runs only that test binary
  - If the file is in `src/`, maps source paths to likely integration test binaries via a lookup table
  - Falls back to all integration tests for unmapped source files
- lefthook pre-commit `backend-unit-tests` job runs `pnpm test:backend:fast` on Rust changes

Memory-budget tests stay `#[ignore]`-d and are run separately (`pnpm test:backend:migrations`
and the existing CI step `cargo test ... -- --ignored memory_budget`).

## Out of Scope

- Test parallelism within a single binary (Rust test harness limitation)
- Mocking Iroh for integration tests (defeats the purpose of integration testing)
