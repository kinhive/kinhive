# TODO: Add memfs-based testable filesystem I/O

## Why
Current filesystem behavior is tested mostly through integration tests against temporary directories. This is reliable, but not ideal for fine-grained unit tests of error paths and edge cases.

Using `memfs` can improve testability by enabling deterministic, fast in-memory filesystem behavior in unit tests.

## Goals
1. Make filesystem-dependent logic unit-testable without real disk I/O.
2. Add coverage for failure scenarios (permission denied, missing files, rename failures).
3. Keep integration tests with real filesystem for end-to-end confidence.

## Scope
- Introduce a `FileSystem` abstraction in backend sync/apply paths.
- Provide two implementations:
  - `RealFileSystem` (production)
  - `MemFileSystem` (tests, backed by `memfs`)
- Add focused unit tests for reconciliation apply behavior.

## Plan
1. Add dependency to [packages/backend/Cargo.toml](packages/backend/Cargo.toml):
   - `memfs` (dev-dependency)
2. Create abstraction (initial target: sync apply layer):
   - `write_file`, `read_file`, `remove_file`, `rename`, `create_dir_all`, `metadata`
3. Refactor apply code to depend on trait, not direct `std::fs` calls.
4. Add unit tests for:
   - Create/update/delete/rename happy paths
   - Rename fallback behavior
   - NotFound delete idempotency
   - FileSystemApplyError conflict recording paths
5. Keep existing integration tests unchanged.

## Risks
- Trait design can become too broad if started from all call-sites.
- Path semantics in memfs may differ from host filesystem.

## Mitigation
- Start with smallest trait needed by apply path only.
- Keep an explicit compatibility integration test with real filesystem.

## Done When
- At least one core sync/apply unit test suite runs without touching disk.
- Existing integration tests still pass.
- No behavior regressions in conflict handling.
