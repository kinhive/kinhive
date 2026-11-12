# Analysis: Backend Memory Budget Testing

## Status

- State: Superseded
- Readiness: Historical record. The suite this analysis introduced has since grown
  beyond its four components; current coverage and budget sources are documented in
  `docs/07-testing-strategy.md`, and the configuration table it is measured against
  lives in initiative #391.
- Superseded-by: `spdd/analysis/GH-153-202611120104-[Analysis]-memory-budget-coverage.md`
- Source: Story 1 (archived)

## Business Context

The backend needs predictable memory behavior as dataset sizes grow. Early regression detection keeps sync stable on constrained machines. The scope covers four areas: reconciliation, mirror_state cursor pagination, read-sync apply pipeline, and watcher scan loop.

### Source

- Story: `spdd/archive/User-story-1/requirements/[User-story-1]backend-memory-budgets-and-regression-guards.md`
- 3 phases: define scenarios → add component guards → CI regression detection

## Project Fingerprint

- **Backend stack**: Rust (axum + Iroh + rusqlite), async tokio runtime
- **Key dependencies**: iroh_docs, rusqlite, tokio, serde
- **Build**: `cargo build` / `cargo test` via pnpm monorepo
- **Test strategy**: Integration tests with real FS (`TempDir`), no mocks

## Domain Concepts Extracted

### Domain Nouns

- Reconciler (sort-merge diff engine)
- MirrorState (SQLite persistence for mirror entries)
- ReadSync (background sync pipeline)
- Watcher (filesystem scan loop)
- Fixtures (synthetic test data)
- RSS (Resident Set Size)

### Action Verbs

- Reconcile (diff local vs remote)
- Paginate (cursor-based iteration)
- Apply (sync entries to filesystem)
- Scan (watcher directory traversal)
- Measure (peak RSS, allocation totals)
- Assert (bounded memory within budget)

## Targeted Codebase Exploration

### Reconciler (`src/reconciler.rs`)

- Core: `reconcile()` function takes local and remote sorted iterators
- Produces `ReconcileAction` enum: `Add`, `Remove`, `Update`, `Rename`
- Internal: rename buffer accumulates potential renames before flush
- **Memory concern**: rename buffer grows proportionally to rename-heavy workloads
- Existing tests in `packages/backend/tests/` validate correctness but not memory

### Mirror State (`src/mirror_state.rs`)

- SQLite store with `mirror_entries` table
- Cursor-based pagination via `list_entries(after_key, limit)` pattern
- **Memory concern**: large result sets without proper cursor use could load entire table
- Existing: unit tests for CRUD, no scale tests

### Read Sync (`src/sync/`)

- `ReadSyncManager` orchestrates background workers per share
- Workers iterate doc entries and apply changes to local FS
- **Memory concern**: applying large batches might retain vectors of pending ops
- Progress tracked in-memory via `HashMap<ShareId, SyncProgress>`

### Watcher (`src/fs/`)

- `WatcherManager` per-share filesystem monitoring
- Scan loop: walk directory tree, compute hashes, compare with doc state
- **Memory concern**: full directory listing held in memory during scan

## Strategic Approach

### Architecture Pattern: Memory Sampling Test Harness

- Create a reusable RSS sampling helper that snapshots process memory at key points
- Use `procfs` crate or `/proc/self/status` on Linux for peak RSS
- Define budget thresholds as `#[should_panic]` or assertion-based tests
- Run in standard `cargo test` — no separate CI job initially

### Fixture Strategy

- Deterministic: use `TempDir` + sequential file generation
- Scale tiers: 10k files (fast), 100k entries (cursor-focused)
- Avoid randomness — reproducible memory profiles

### Risk Analysis

- **Low risk**: Pure addition of test code, no production changes
- **Medium concern**: RSS measurement portability (Linux /proc required in CI)
- **Mitigation**: Gate memory tests behind `#[cfg(target_os = "linux")]` or feature flag

## Existing SPDD Context

- Baseline canvas: `spdd/prompt/baseline-share-join.md` (covers sync flow)
- Baseline canvas: `spdd/prompt/baseline-ticket-permissions.md` (covers ticket stores)
- Both confirm module boundaries: reconciler, mirror_state, sync/, fs/
- Norms: `spdd/template/backend-norms.md` — integration tests with real FS

## Recommendations

1. Start with Phase 1+2 (fixtures + component guards) — highest value, lowest risk
2. Defer Phase 3 (CI regression) until budgets are validated locally
3. Implement RSS helper as a test utility in `packages/backend/tests/`, not production code
4. Use `#[ignore]` attribute on memory tests for normal `cargo test` runs; explicit `cargo test -- --ignored` for memory suite
