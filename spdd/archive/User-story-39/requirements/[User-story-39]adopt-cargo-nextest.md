# User Story 39: Adopt `cargo-nextest` for Test Execution

## Summary

Replace `cargo test` with `cargo-nextest` for parallel process-based test execution, improving test suite throughput by 20-40%.

## Motivation

- `cargo test` runs tests as threads in a single process — limited parallelism for integration tests
- `cargo-nextest` runs each test as a separate process with better scheduling
- Integration tests (Iroh endpoint startup) benefit most from process isolation
- Better failure output and retry support

## Acceptance Criteria

- [x] `cargo-nextest` installed in devcontainer
- [x] `pnpm test:backend` script uses `cargo nextest run`
- [x] CI workflow uses nextest (`cargo nextest run --profile ci`)
- [x] All 297+ backend tests pass with nextest
- [x] Lefthook does NOT use nextest (pre-commit hooks run clippy, not full tests)
- [x] `.config/nextest.toml` configured with sensible defaults

## Implementation

1. Install nextest: `cargo install cargo-nextest --locked` (devcontainer + CI)
2. Create `.config/nextest.toml`:

   ```toml
   [profile.default]
   retries = 0
   fail-fast = true

   [profile.ci]
   retries = 2
   fail-fast = false
   ```

3. Update `package.json` script: `"test:backend": "cargo nextest run --manifest-path packages/backend/Cargo.toml"`
4. Update CI workflow to use `cargo nextest run --profile ci`
5. Keep `cargo test` available as fallback (no removal)

## Technical Notes

- Nextest doesn't support `#[bench]` or doc-tests (use `cargo test --doc` separately if needed)
- Process-per-test isolation may surface hidden shared state bugs (this is a feature)
- Archive format: `cargo nextest archive` can speed up CI by separating compilation from test execution
- JUnit XML output: `--message-format libtest-json` for CI reporting

## Status

- State: Done
- Readiness: All acceptance criteria met — nextest configured locally and in CI

## Dependencies

- None

## Effort Estimate

Small (tool install + config + script update)

## Archive

- archived: 2026-10-28
