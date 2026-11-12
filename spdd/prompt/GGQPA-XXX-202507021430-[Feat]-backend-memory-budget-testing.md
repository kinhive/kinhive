# Backend Memory Budget Testing

**Status:** Phases 1–3 Implemented | Superseded by `spdd/analysis/GH-153-202611120104-[Analysis]-memory-budget-coverage.md`

## Requirements

Establish predictable memory behavior and early regression detection for core backend components under growing datasets:

- Measure peak RSS and allocation patterns for reconciliation, mirror_state pagination, read-sync apply, and watcher scan
- Define repeatable synthetic fixtures at two scale tiers (10k files, 100k entries)
- Assert bounded memory growth — fail when peak RSS exceeds budget thresholds
- Enable memory tests as an opt-in suite alongside existing `cargo test`

Scope boundaries:

- Test code only — no production code changes
- Four components: reconciler, mirror_state, read-sync, watcher
- Linux-only RSS measurement (gate with `#[cfg(target_os = "linux")]`)
- Out of scope at the time: CI integration (Phase 3, since implemented — the suite runs in the
  `Rust Memory Budget Tests` step on the default branch), allocator-level profiling (future work)

## Entities

```mermaid
classDiagram
direction TB

class RssSampler {
    +peak_rss_kb: u64
    +samples: Vec~RssSample~
    +new() Self
    +sample() RssSample
    +peak() u64
    +assert_under(budget_kb: u64)
}

class RssSample {
    +rss_kb: u64
    +timestamp: Instant
    +label: String
}

class FixtureBuilder {
    +dir: TempDir
    +file_count: usize
    +new(file_count: usize) Self
    +with_unchanged_files(count: usize) Self
    +with_updated_files(count: usize) Self
    +with_renamed_files(count: usize) Self
    +build() TempDir
}

class MemoryBudget {
    +component: String
    +fixture_name: String
    +max_rss_kb: u64
    +tolerance_pct: u8
}

RssSampler "1" -- "*" RssSample : collects
FixtureBuilder --> TempDir : produces
MemoryBudget --> RssSampler : validates against
```

## Approach

1. **RSS Sampling via procfs**:
   - Read `/proc/self/status` for `VmRSS` field (Linux-specific)
   - Sample before, during, and after operation under test
   - Assert peak RSS stays within defined budget (with tolerance %)
   - Gate all memory tests with `#[cfg(target_os = "linux")]`

2. **Deterministic Fixture Generation**:
   - Use `TempDir` + sequential file creation (no randomness)
   - Builder pattern for fixture construction with configurable scenarios
   - 10k file tier for reconciler/watcher, 100k entry tier for mirror_state

3. **Opt-in Test Suite**:
   - Mark memory tests with `#[ignore]` so normal `cargo test` skips them
   - Run explicitly: `cargo test --manifest-path packages/backend/Cargo.toml -- --ignored`
   - Group under `tests/memory_budget.rs` integration test file

4. **Budget Definition**:
   - Initial budgets derived from baseline measurements (run once, capture, set threshold)
   - 15% tolerance to avoid flaky failures across machines
   - Document budgets alongside test code

## Structure

### Module Architecture

1. Test utilities: `packages/backend/tests/common/rss.rs` — RSS sampling helper
2. Test utilities: `packages/backend/tests/common/fixtures.rs` — Fixture builder
3. Integration test: `packages/backend/tests/memory_budget.rs` — All memory budget tests
4. Under test: `src/reconciler.rs`, `src/mirror_state.rs`, `src/sync/`, `src/fs/`

### Dependencies

1. `memory_budget.rs` → `common::rss` (sampling), `common::fixtures` (data generation)
2. `memory_budget.rs` → production modules (reconciler, mirror_state) for exercising real code paths
3. `rss.rs` → `std::fs::read_to_string("/proc/self/status")` (Linux only)
4. `fixtures.rs` → `tempfile::TempDir`, `std::fs`

### Trait/Interface Relationships

1. `RssSampler` is a standalone test utility struct, no traits
2. `FixtureBuilder` uses builder pattern with method chaining
3. No production code interfaces change

## Operations

### Create RSS Sampler Utility - `tests/common/rss.rs`

1. Responsibility: Measure process RSS at sample points during tests
2. Location: `packages/backend/tests/common/rss.rs`
3. Public interface:
   - `pub fn new() -> RssSampler` — Initialize with baseline sample
   - `pub fn sample(&mut self, label: &str) -> RssSample` — Read VmRSS from `/proc/self/status`
   - `pub fn peak(&self) -> u64` — Return highest RSS seen across all samples (in KB)
   - `pub fn assert_under(&self, budget_kb: u64)` — Panic with details if peak exceeds budget
4. Implementation:
   - Parse `/proc/self/status` for line starting with `VmRSS:`
   - Extract numeric value in KB
   - Store in `samples` vec with label and timestamp
5. Constraints: `#[cfg(target_os = "linux")]` on entire module

### Create Fixture Builder - `tests/common/fixtures.rs`

1. Responsibility: Generate deterministic test file trees at scale
2. Location: `packages/backend/tests/common/fixtures.rs`
3. Public interface:
   - `pub fn new(file_count: usize) -> FixtureBuilder`
   - `pub fn with_unchanged_files(self, count: usize) -> Self`
   - `pub fn with_updated_files(self, count: usize) -> Self`
   - `pub fn with_renamed_files(self, count: usize) -> Self`
   - `pub fn build(self) -> TempDir`
4. Implementation:
   - Create TempDir
   - Generate files with deterministic names (`file_00001.txt` to `file_NNNNN.txt`)
   - Updated files: write different content (append marker)
   - Renamed files: use `old_NNNNN.txt` → `new_NNNNN.txt` pattern
   - Content: fixed string + file index (deterministic hash)
5. Constraints: Sequential naming for reproducible sort order

### Create Reconciler Memory Test

1. Responsibility: Assert reconciler rename buffer stays bounded under 10k-file rename-heavy workloads
2. Location: `packages/backend/tests/memory_budget.rs`
3. Test: `#[tokio::test] #[ignore] async fn reconciler_rename_heavy_memory_bounded()`
4. Steps:
   - Build fixture: 10k files, 20% renamed
   - Create RssSampler, take baseline
   - Run reconciler against fixture pair
   - Sample after reconciliation
   - Assert peak RSS under budget (e.g., 50 MB for 10k files)

### Create Mirror State Pagination Memory Test

1. Responsibility: Assert cursor pagination memory stays flat across 100k entries
2. Location: `packages/backend/tests/memory_budget.rs`
3. Test: `#[tokio::test] #[ignore] async fn mirror_state_cursor_memory_flat()`
4. Steps:
   - Create MirrorStateStore with TempDir
   - Insert 100k entries
   - Sample RSS baseline
   - Iterate all entries using cursor pagination (page size: 1000)
   - Sample RSS after each page
   - Assert peak RSS growth under budget (< 10 MB growth over baseline)

### Create Sync Apply Memory Test

1. Responsibility: Assert read-sync apply pipeline doesn't retain unbounded vectors
2. Location: `packages/backend/tests/memory_budget.rs`
3. Test: `#[tokio::test] #[ignore] async fn sync_apply_no_unbounded_retention()`
4. Steps:
   - Set up share with 10k files
   - Run sync apply cycle
   - Assert peak RSS bounded

### Create Watcher Scan Memory Test

1. Responsibility: Assert watcher directory scan memory proportional to tree size
2. Location: `packages/backend/tests/memory_budget.rs`
3. Test: `#[tokio::test] #[ignore] async fn watcher_scan_memory_proportional()`
4. Steps:
   - Create directory tree with 10k files
   - Sample RSS before scan
   - Run watcher scan
   - Sample RSS after scan
   - Assert peak RSS under budget

## Norms

Include from `spdd/template/backend-norms.md`:

- Zero clippy warnings, cargo fmt enforced
- Integration tests with real FS (TempDir)
- Verification checklist: fmt → clippy → test

Feature-specific:

- All memory tests gated with `#[cfg(target_os = "linux")]`
- All memory tests marked `#[ignore]` for opt-in execution
- Budget thresholds documented as constants with rationale comments
- No production code modifications — test code only
- Deterministic fixtures — no randomness, reproducible across runs

## Safeguards

Include from `spdd/template/global-safeguards.md` plus:

1. **No production changes**: This feature adds test code only — do NOT modify `src/` files
2. **Linux-only gating**: All procfs-dependent code must be behind `#[cfg(target_os = "linux")]`
3. **Opt-in execution**: Memory tests must use `#[ignore]` — normal `cargo test` must not run them
4. **No invented thresholds**: Every budget is a round MiB ceiling above a measured value, with
   the measurement recorded in the constant's comment. There is no fixed tolerance factor.
5. **No randomness in fixtures**: All test data must be deterministic for reproducibility
6. **Module boundary respect**: Tests exercise production APIs but do NOT reach into private internals
7. **No new dependencies**: Use `/proc/self/status` directly — do NOT add procfs crate dependency
