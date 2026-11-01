## 2026-11-01 — test(backend): serialize memory-budget tests on one measurement lock

- Scope: `packages/backend/tests/memory_budget.rs` (one shared measurement lock, acquired by every test).
- Why lightweight: test-harness isolation fix. No production code, event, schema, API or policy change.
- Risk check: the lock only orders the nine `#[ignore]`-d tests within their own binary, so a test's RSS growth cannot include a sibling's allocations; production paths and the nextest route (`pnpm test:backend:memory`, one process per test) are untouched. Measured on this branch with the CI command `cargo test --manifest-path packages/backend/Cargo.toml -- --ignored memory_budget`: 3 of 5 unlocked runs fail at 32.3-32.5 MB against the 32 MB budget, and 4 of 4 locked runs pass (including `--test-threads=9`).
- Follow-up: the CI step can switch to `pnpm test:backend:memory` once the App holds `workflows: write` or the owner edits `.github/workflows/ci.yml`; the lock keeps the current step honest either way.
