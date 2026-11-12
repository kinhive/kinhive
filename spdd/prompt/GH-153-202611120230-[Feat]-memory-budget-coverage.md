# REASONS Canvas: Memory Budget Coverage for the 512 MB Target

## Linked Work Items

- Story: #153 — `User Story 21: Extend Memory Budget Testing Cases` (milestone
  `Memory: 512 MB target`, sub-issue of initiative #391).
- Analysis: `spdd/analysis/GH-153-202611120104-[Analysis]-memory-budget-coverage.md`.
- Initiative and the `C1..C5` budget table: #391.
- Out of scope, delivered by #390 / PR #393: C4 (whole-blob materialisation) and C5
  (per-failed-peer retry state), and their guards
  `memory_budget_c4_blob_fetch_growth_is_flat_in_blob_size` /
  `memory_budget_c5_unreachable_peers_stay_bounded`.

## R — Requirements

### Goal

Every configuration in initiative #391's budget table has a regression test, and every structure
that grows with an input the configurations do not bound has a component growth test, so the
512 MB target is a measured property rather than a claim.

### In Scope

- Configuration tests for **C3** (joined space, M ≤ 100k files, metadata only) and **C2** (idle
  node, N ≤ 50 spaces, each owned by a distinct peer).
- Component growth tests for four structures whose cost scales with an input the configurations do
  not bound: the `ReadSyncManager` per-share progress maps, the boot-time projection-cache rebuild,
  query-time whole-stream event replay (including the `edge:*` fold), and the trust discoverable
  corpus.
- Documentation reconciliation: `docs/07-testing-strategy.md`, plus a `## Status` block on the
  legacy analysis and the retired Phase-3 deferral in its Canvas.
- A verification-log row on #391 recording the C2 and C3 results.

### Out of Scope

- **C4 / C5** — owned by #390 and delivered by PR #393. The blob path and the retry ledger are not
  re-bounded here.
- **Production changes.** A measurement that exceeds its configuration budget produces a linked
  follow-up issue, never a production change carried by this test PR.
- **CI workflow changes.** The suite runs on the default branch only
  (`.github/workflows/ci.yml`, `if: github.event_name != 'pull_request'`). That is documented as a
  finding; changing it is a separate decision, and Actions minutes are scarce here.
- Runtime memory profiling and heap allocation tracking in production (observability).

### Acceptance Criteria

Every test lives in `packages/backend/tests/memory_budget.rs`, is `#[ignore]`, takes
`MEASUREMENT_LOCK`, uses `RssSampler`, and carries a `Spec:` annotation. "Measured" budgets are
round MiB ceilings above the measured value, with the measured value in a comment next to the
constant.

- [ ] **C3 — large manifest reconciliation.** `memory_budget_c3_manifest_reconcile_100k_entries`
      seeds a 100k-entry remote manifest (metadata only, no blob transfer) and reconciles it through
      the `share_service` path. Asserts peak ≤ 256 MB (#391 C3) plus a growth constant set from the
      measurement.
- [ ] **C2 — idle node, 50 distinct peers.** `memory_budget_c2_idle_fifty_distinct_peers` starts 50
      peer processes plus the node under test through `scripts/e2e-peers.sh`, has each peer own one
      space and the node under test join all 50, then idles and samples the node under test from
      `/proc/<pid>/status`. Asserts peak ≤ 128 MB (#391 C2) and per-space growth ≤ 1 MB. Periodic,
      **not** in CI.
- [ ] **Sync session state.** `memory_budget_read_sync_progress_released_on_stop` starts and stops
      sync for up to 50 shares through `ReadSyncManager` and measures residual growth after all are
      stopped. Budget: to be measured.
- [ ] **Projection cache rebuild.** `memory_budget_projection_cache_rebuild_many_streams` seeds
      ticket, peer and trust streams and runs `rebuild_projection_caches`. Budget: to be measured,
      and must fit inside the C2 headroom.
- [ ] **Event replay for long streams.** `memory_budget_event_replay_long_non_terminal_stream` seeds
      one non-terminal stream well beyond `STORE_SNAPSHOT_THRESHOLD` and an `edge:*` log, then drives
      `materialize_ticket_projection` / `materialize_peer_grants_for_stream` and the `edge_state()`
      fold. Budget: to be measured.
- [ ] **Trust discoverable corpus.** `memory_budget_trust_discoverable_many_grants` seeds
      `trust_state_cache` for 50 spaces with a recorded grantee count, then calls
      `trust_service::list_discoverable`. Budget: to be measured.
- [ ] **Over-budget follow-ups.** For any area whose measurement exceeds its configuration budget (or
      whose growth scales with an input the configuration does not bound), a linked follow-up issue
      names the production change. The test PR does not carry the production change.
- [ ] **Documentation reconciliation.** `docs/07-testing-strategy.md` lists every test in the suite
      instead of four components, states that the suite runs on the default branch only, and drops
      the "15% tolerance" claim. The legacy analysis gains a `## Status` block and its Canvas no
      longer says Phase 3 (CI) is deferred.
- [ ] **Initiative log.** #391's verification log gains a row recording the C2 and C3 results.

### Non-functional Requirements

- **Serial execution.** `MEASUREMENT_LOCK` serialises every memory test because `RssSampler` reads
  process-wide RSS. Seeding at 100k stays single-transaction (`sqlite_seed`) so its cost lands in
  the seed, not in the measurement.
- **Measurement surface.** An in-process test measures the test process; a per-node budget is
  measured on a node process. C2 therefore runs against real backend processes and samples
  `/proc/<pid>/status`, never `RssSampler`.
- **Determinism.** Fixtures are generated deterministically; no randomness and no wall-clock
  dependence in the assertions.

## E — Entities

```mermaid
classDiagram
    class RssSampler {
      +sample(label)
      +peak() u64
      +baseline() u64
      +growth() u64
      +assert_peak_under(kib)
      +assert_growth_under(kib)
    }
    class MemoryBudgetTest {
      <<integration test>>
      +MEASUREMENT_LOCK
      +budget constant
      +measured value comment
    }
    class PeerProcessHarness {
      <<scripts/e2e-peers.sh>>
      +peers.tsv
      +up --peers N
      +down
      +sample /proc/pid/status
    }
    MemoryBudgetTest --> RssSampler : in-process areas
    MemoryBudgetTest --> PeerProcessHarness : C2 only
```

- **`RssSampler`** — reads `VmRSS` from `/proc/self/status`; peak, baseline, growth and the two
  assertion helpers. Reused unchanged.
- **`MemoryBudgetTest`** — one `#[ignore]` integration test per area, holding `MEASUREMENT_LOCK` for
  its whole body (fixtures included) so growth reflects only the operation under test.
- **`PeerProcessHarness`** — `scripts/e2e-peers.sh`, which allocates per-peer data dirs, HTTP ports,
  iroh UDP ports and admin tokens and writes `peers.tsv`. C2 extends it with a scenario that owns one
  space per peer and joins all of them from the node under test.

## A — Approach

### Chosen Strategy

Hybrid: configuration tests for C2 and C3 (asserting the #391 peak) plus component growth tests for
the four unbounded structures. A configuration test answers whether the budget holds for the
configuration as defined; a component test answers whether a structure scales with an input the
configuration does not exercise (shares ever started, stream length, request count, grantee count).
This is the shape PR #393 already chose for C4/C5, so the suite stays consistent.

The two configuration tests do not share a harness. C3 stays in `memory_budget.rs` (in-process,
`RssSampler`, the existing shape). C2 cannot: 50 distinct peers means 50 processes, so it drives
`scripts/e2e-peers.sh` and samples the node under test from `/proc/<pid>/status`.

### Rejected Alternatives

- **One test per configuration only** — rejected: a configuration test sees only process peak. It
  cannot attribute a regression to a structure, it hides a slow leak behind a generous ceiling (the
  progress maps grow with shares ever started; an idle C2 snapshot never starts and stops a share),
  and it never exercises request-driven surfaces (the trust endpoint, query-time replay).
- **One test per component surface only** — rejected: no test then answers "does C2 or C3 fit its
  budget", which is the question the initiative's verification log asks.
- **An in-process C2** — rejected: 50 app instances inside the test process measure the harness, not
  the node. The owner settled the shape as 50 distinct peer nodes, which forces the process layer.

### Migration / Rollout

No production code changes. The suite gains six `#[ignore]` tests in the existing target, inherits
`pnpm test:backend:memory`, and lengthens the default-branch job by the new tests' wall time. C2 is
outside CI entirely and is run on demand.

### Cadence

C2 is periodic for now, **not** in CI. 51 processes at ~65 MB each need ~3.4 GB of RAM, which does
not fit a 5 GiB container already serving other work and does not belong in a per-batch job while
the repository is private and Actions minutes are the binding constraint. It rejoins the CI question
**once the repository is public** (#190), alongside the heavy-suite cadence #262 parks on the same
event. Until then it is an occasional run recorded in #391's verification log.

The command that runs it, from the repository root:

```bash
E2E_PEERS_BIN=target/debug/kinhive-backend scripts/e2e-peers.sh run c2 --peers 51
```

`C2_OWNER_PEERS` (default 50), `C2_PEAK_BUDGET_KIB` (default 128 MiB) and
`C2_PER_SPACE_BUDGET_KIB` (default 1 MiB) override the scenario's sizing and budgets.

## S — Structure

### Modified Files

- `packages/backend/tests/memory_budget.rs` — six new tests, their budget constants and their
  fixture helpers.
- `packages/backend/tests/common/sqlite_seed.rs` — bulk seeders for the tables the new tests fill at
  volume (`events`, `trust_state_cache`), single-transaction like the existing ones.
- `scripts/e2e-peers.sh` — a `c2` scenario that owns one space per peer, joins all of them from the
  node under test, and reports the node's RSS baseline, peak and per-space growth.
- `docs/07-testing-strategy.md` — the suite list, the default-branch-only gate, and the tolerance
  claim.
- `spdd/analysis/GGQPA-XXX-202507021400-[Analysis]-backend-memory-budget-testing.md` — a `## Status`
  block.
- `spdd/prompt/GGQPA-XXX-202507021430-[Feat]-backend-memory-budget-testing.md` — Phase 3 no longer
  described as deferred.

### New Files

None. Every test lands in the existing target; the C2 scenario extends the existing harness.

### External Contracts

No API, schema or wire-format change. The observable contract is the test suite itself:
`pnpm test:backend:memory` runs every test in the target, and `scripts/e2e-peers.sh c2` runs the
process-level configuration.

## O — Operations

```rust
// memory_budget.rs — C3
async fn memory_budget_c3_manifest_reconcile_100k_entries();
```

- Preconditions: none beyond the test's own fixtures.
- Postconditions: a 100k-entry manifest has been reconciled through the `share_service` path; the
  measured peak and growth are printed next to their budgets.
- Side effects: a `TempDir` mirror root and a temporary doc.
- Error modes: a manifest read or reconcile failure panics with the cause.

```rust
// memory_budget.rs — component areas
async fn memory_budget_read_sync_progress_released_on_stop();
async fn memory_budget_projection_cache_rebuild_many_streams();
async fn memory_budget_event_replay_long_non_terminal_stream();
async fn memory_budget_trust_discoverable_many_grants();
```

- Preconditions: each takes `MEASUREMENT_LOCK` before building fixtures.
- Postconditions: the measured growth is printed and asserted against a constant set from it.
- Side effects: temporary SQLite databases and seeded streams.
- Error modes: a seed or replay failure panics with the cause.

```bash
# scripts/e2e-peers.sh — C2
scripts/e2e-peers.sh c2 --peers 51
```

- Preconditions: a backend binary at `target/release/kinhive-backend` or `E2E_PEERS_BIN`; enough
  free memory for 51 processes.
- Postconditions: each peer owns one space, the node under test joined all of them, and the node's
  RSS baseline, peak and per-space growth are printed.
- Side effects: a run root under `E2E_PEERS_ROOT`; `down` removes it.
- Error modes: exits non-zero when a peer never answers `/api/nodeInfo`, when a join fails, or when
  the measured peak exceeds the C2 budget.

Call sequence (C3): seed the doc manifest → seed matching tracked state → run one read-mirror
cycle → sample. Call sequence (C2): `up --peers 51` → per-peer `shareCreate` → `invites/create` +
`invites/redeem` on the node under test → idle → sample `/proc/<pid>/status` → `down`.

## N — Norms

- Budget constants are round MiB ceilings with the measured value in a comment, matching the
  convention PR #393 established.
- Test names follow the `memory_budget_<area>_<shape>` pattern; configuration tests carry the
  `c<N>_` prefix.
- Fixtures are deterministic; no randomness.
- Seeding at volume goes through `sqlite_seed` in one transaction.
- Every test carries a `Spec:` annotation naming the section it guards.
- SPDD: full flow (this Canvas); commits carry `Story: #153`.

## S — Safeguards

### Integration Tests

- Each new test prints its measured peak or growth and asserts it against its constant, so the run
  output is the evidence and a regression fails on the assertion rather than on a threshold nobody
  can read.
- C2 asserts the peer count it actually started, so a run that silently stood up fewer peers fails
  instead of passing on a cheaper configuration.
- The C3 test asserts the reconciled action count, so a manifest that never reached the reconciler
  cannot pass as a bounded measurement.

### Static / Lint Rules

- `cargo fmt --check`, `cargo clippy --tests -- -D warnings`.
- `pnpm check:spec-links` — every new test's `Spec:` annotation must resolve.

### Observability

Every test prints its measurement to stderr (`eprintln!`), which nextest surfaces on a failing run
and with `--no-capture` on a passing one. The C2 scenario prints baseline → after → growth →
per-space → projected at the bound.

## S — Success Criteria

- `pnpm test:backend:memory` exits 0 with every new test listed by name and printing its measured
  value beside its budget.
- `scripts/e2e-peers.sh run c2 --peers 51` exits 0 and prints a peak inside 128 MB with a per-space
  growth inside 1 MB.

### Measured on this branch (debug binary)

| Area               | Workload                               | Measured                                     | Budget                    |
| ------------------ | -------------------------------------- | -------------------------------------------- | ------------------------- |
| C3 manifest        | 100k entries, matching tracked state   | peak 131 MB, growth 20.3 MB                  | peak 256 MB, growth 96 MB |
| C2 idle node       | 50 spaces from 50 distinct peers       | peak 89.5 MB, growth 24.1 MB (494 KiB/space) | peak 128 MB, 1 MB/space   |
| Sync progress maps | 50 shares started and stopped          | growth 5.5 MB, both maps still 50 entries    | growth 8 MB               |
| Projection rebuild | 2k streams per kind, 4 events each     | growth 5.9 MB                                | growth 64 MB              |
| Event replay       | 20k events per stream, 5k edge streams | growth 10.8 MB                               | growth 64 MB              |
| Trust discoverable | 50 rows × 200 grants                   | growth 1.6 MB                                | growth 32 MB              |

The sync-progress measurement is the one area that reproduces the analysis's finding: `stop_doc`
releases the task handle and leaves both per-share maps populated, so a node that joins and leaves
spaces keeps one entry per share it has ever synced. The test bounds the residual growth and prints
the map sizes; the pruning fix is a linked follow-up issue, not part of this PR.

- `docs/07-testing-strategy.md` lists the suite's tests, states the default-branch-only gate, and no
  longer claims a fixed tolerance.
- #391's verification log carries a row with the C2 and C3 results.
