# User Story 40: CI Performance Improvements (Remaining Items)

## Summary

Umbrella story to track remaining CI/build performance improvements from `docs/09-ci-performance-analysis.md` that are not covered by Story 38 (mold) or Story 39 (nextest).

## Items to Storify When Prioritized

| #   | Item                                           | Priority | Notes                                           |
| --- | ---------------------------------------------- | -------- | ----------------------------------------------- |
| 3   | Shared Rust cache (`Swatinem/rust-cache@v2`)   | HIGH     | ✅ Done — already in CI, now shared within jobs |
| 4   | Optimize dev profile deps (`opt-level`)        | HIGH     | ✅ Done — `opt-level = 1` in root Cargo.toml    |
| 5   | `sccache` in CI                                | MEDIUM   | Network-dependent; deferred                     |
| 6   | Combine clippy + test compilation (`--tests`)  | MEDIUM   | Deferred — parallel execution preferred         |
| 7   | Cache Playwright browsers                      | MEDIUM   | ✅ Done — actions/cache@v4 in CI                |
| 8   | `cargo-chef` for Docker layers                 | MEDIUM   | Docker build only; deferred                     |
| 9   | Release profile optimization (thin LTO, strip) | LOW      | ✅ Done — `lto = "thin"` + `strip = true`       |
| 10  | rust-analyzer check-only config                | LOW      | Already partially configured                    |

## Acceptance Criteria

- [ ] Each item above is implemented or has its own story when prioritized
- [ ] Reference doc `docs/09-ci-performance-analysis.md` updated to reflect completed items

## Status

- State: Partial
- Readiness: Items 3, 4, 7, 9 implemented. Items 5, 6, 8, 10 deferred.

## Dependencies

- Story 38 (mold) — in progress
- Story 39 (nextest) — in progress
- CI workflow must exist before items 3, 5, 6, 7 can be implemented
