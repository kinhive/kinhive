# User Story 40: CI Performance Improvements (Remaining Items)

## Summary

Umbrella story to track remaining CI/build performance improvements from `docs/09-ci-performance-analysis.md` that are not covered by Story 38 (mold) or Story 39 (nextest).

## Items to Storify When Prioritized

| #   | Item                                           | Priority | Notes                        |
| --- | ---------------------------------------------- | -------- | ---------------------------- |
| 3   | Shared Rust cache (`Swatinem/rust-cache@v2`)   | HIGH     | Requires CI workflow         |
| 4   | Optimize dev profile deps (`opt-level`)        | HIGH     | May affect debug experience  |
| 5   | `sccache` in CI                                | MEDIUM   | Network-dependent            |
| 6   | Combine clippy + test compilation (`--tests`)  | MEDIUM   | Quick config change          |
| 7   | Cache Playwright browsers                      | MEDIUM   | Requires CI workflow         |
| 8   | `cargo-chef` for Docker layers                 | MEDIUM   | Docker build only            |
| 9   | Release profile optimization (thin LTO, strip) | LOW      | Production builds            |
| 10  | rust-analyzer check-only config                | LOW      | Already partially configured |

## Acceptance Criteria

- [ ] Each item above is implemented or has its own story when prioritized
- [ ] Reference doc `docs/09-ci-performance-analysis.md` updated to reflect completed items

## Status

- State: Defined
- Readiness: Not ready (depends on Stories 38, 39)

## Dependencies

- Story 38 (mold) — in progress
- Story 39 (nextest) — in progress
- CI workflow must exist before items 3, 5, 6, 7 can be implemented
