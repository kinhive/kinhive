## 2026-10-26 — Story 71: name-map memory budget tests (PR #50 review)

- Scope: packages/backend/tests/memory_budget.rs, packages/backend/tests/common/sqlite_seed.rs
- Why lightweight: test-only addition answering a PR #50 review request — RSS budget tests quantifying what the Story 71 name map keeps in memory with many tiny files. No runtime code changes.
- Risk check: full `memory_budget` suite passes (9 tests). New measurements at 100k tiny aliased files (worst case: every name needs an alias): `NameMapIndex` ~25 MB (~256 bytes/file), `MirrorStateStore` reverse cache priming ~27 MB (~275 bytes/file). Budgets set at 30/32 MB. Clippy (`-D warnings`) + fmt clean.
- Follow-up: revisit the per-file budget if the name-map representation changes (e.g. path interning to cut the duplicated wire/local byte copies).
