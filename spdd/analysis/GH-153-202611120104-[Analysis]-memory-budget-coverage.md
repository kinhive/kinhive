# Analysis: Memory budget coverage for the 512 MB target: what the suite does not cover yet

## Status

- State: Active
- Readiness: Canvas-ready — scope, per-area tests and budget sources are settled below; component
  budgets are "to be measured" by design (measure first, then bound), which does not block taking
  the card.
- Source: #153
- Snapshot: `origin/main` @ `476b4ec` (merge of PR #392). Paths are relative to the repository
  root unless a sentence says otherwise. Bare file names (`config.rs`, `event_store.rs`,
  `projection_cache.rs`, `progress.rs`, `share_service.rs`, `startup.rs`, `routes.rs`,
  `handlers/…`, `services/…`) resolve under `packages/backend/src/`.

## Business Input

Issue #153 (`User Story 21: Extend Memory Budget Testing Cases`, `type:story` + `state:draft`,
milestone `Memory: 512 MB target`, sub-issue of initiative #391) was imported from the legacy
file-based card `requirements/[User-story-21]extend-memory-budget-testing.md`. The owner asked for
the card to be modernised and made ready to be taken — moved from `state:draft` to
`state:defined` — rather than left as a draft.

The card is stale in three ways. Its `## Status` says `Readiness: Proposed — no detailed
acceptance criteria yet` and its `## Acceptance Criteria` section reads `_To be defined when this
story is prioritized._`. Its `## Potential Areas (to be detailed)` section is a six-bullet wish
list with no budgets, no test names and no measurement. And it predates the configuration table
of #391, so it neither says which configuration (`C1`..`C5`) each area belongs to nor notices that
one of its bullets is now owned by #390.

This analysis therefore ends with a paste-ready acceptance-criteria set, not a research plan.

**Decision (taken by the owner's delegate; recorded, not re-opened).** #153 becomes the
coverage-completion card for the 512 MB initiative: its scope is exactly the areas with no budget
today — configurations C2 and C3, plus the component surfaces A–E below. Each area is measured
first and bounded from the measurement; where a measurement exceeds its configuration budget, the
production change is named as a separate, explicit item rather than folded into a test PR. The
card stays one story with per-area acceptance criteria, so a partial delivery is visible. The
default-branch-only CI gate is in scope as a documented finding only.

## Linked Work Items

- #153 — this card; the analysis re-scopes it.
- #391 — the 512 MB initiative; owns the configuration table (C1–C5) that is the spine of this
  analysis, and the verification log row `2026-11-11 | 8c3bd30a | C1, C4, C5 (partial) | C1 pass
(34 MB), C4 fail (567 MB @ 600 MB blob), C5 fail (795 MB @ 11 dead peers)`.
- #390 and PR #393 — own C4 (whole-blob materialisation) and C5 (per-failed-peer retry state) and
  the guards for both. Out of scope here. They also create a **file collision**: PR #393 rewrites
  `packages/backend/tests/memory_budget.rs` (11 tests, `*_KB` → `*_KIB` constants, a
  `TestDownloadCluster` import), which is the file every new test in this card lands in. #153 is
  therefore `blockedBy` #390 and branches from the tree after #393 merges.
- `spdd/analysis/GGQPA-XXX-202507021400-[Analysis]-backend-memory-budget-testing.md` — the legacy
  analysis that introduced the memory suite.
- `spdd/prompt/GGQPA-XXX-202507021430-[Feat]-backend-memory-budget-testing.md` — its Canvas.

## Project Fingerprint

The backend is Rust (`axum` + Iroh, SQLite persistence, Cedar policy), tested with
`cargo nextest`. Memory budgets live in one integration-test target,
`packages/backend/tests/memory_budget.rs` (502 lines, nine `#[ignore]` tests), built on two shared
helpers: `packages/backend/tests/common/rss.rs` (`RssSampler` — peak, baseline and growth read
from `VmRSS` in `/proc/self/status`, with `assert_peak_under` / `assert_growth_under`, Linux-gated)
and `packages/backend/tests/common/sqlite_seed.rs` (single-transaction bulk seeding:
`batch_insert_mirror_entries`, `batch_insert_name_map`, `name_map_local_path`,
`name_map_wire_path`). Because `RssSampler` reads process-wide RSS, the tests serialise on a
static `MEASUREMENT_LOCK`.

The suite is invoked by `package.json:41`
(`cargo nextest run --manifest-path packages/backend/Cargo.toml --test memory_budget --run-ignored ignored-only`).
The `--test memory_budget` form is deliberate: commit `4350f10` replaced an `-E 'binary(...)'`
filter because nextest applies `-E` after the build and so compiled all 46 test targets to run one.

CI runs it as step `Rust Memory Budget Tests` (`.github/workflows/ci.yml:354-355`) inside job
`quality-and-unit` (`ci.yml:266`), which is gated `if: github.event_name != 'pull_request'`
(`ci.yml:270`). The suite therefore runs on the default branch only: a PR that touches a memory
path gets no memory signal before merge.

The nine existing tests:

| Test                                                 | Workload                         | Budget                     |
| ---------------------------------------------------- | -------------------------------- | -------------------------- |
| `memory_budget_reconciler_rename_heavy`              | 10k files, 20% renames           | peak ≤ 150 MB              |
| `memory_budget_reconciler_low_memory_bounded`        | reconciler low-memory mode       | peak ≤ 150 MB (same const) |
| `memory_budget_mirror_cursor_flat`                   | 100k mirror entries              | growth ≤ 20 MB             |
| `memory_budget_reconciler_cursor_growth`             | 10k entries                      | growth ≤ 30 MB             |
| `memory_budget_blob_share_index_100k`                | 100k index entries               | growth ≤ 40 MB             |
| `memory_budget_blob_share_index_replace_no_leak`     | index replacement                | growth ≤ 15 MB (inline)    |
| `memory_budget_blob_share_index_multi_share`         | several shares                   | growth ≤ 25 MB (inline)    |
| `memory_budget_name_map_index_many_tiny_files`       | 100k tiny aliased names          | growth ≤ 30 MB             |
| `memory_budget_name_map_cache_prime_many_tiny_files` | name-map cache prime, tiny files | growth ≤ 32 MB             |

## Relevant Codebase Surface

The #391 configuration table that every area is placed against:

| #   | Configuration                                                    | Bound on the input | Budget |
| --- | ---------------------------------------------------------------- | ------------------ | ------ |
| C1  | Idle node, no spaces                                             | —                  | 64 MB  |
| C2  | Idle node, N spaces, all peers reachable                         | N ≤ 50             | 128 MB |
| C3  | Node joined to a space with M files, metadata only (no transfer) | M ≤ 100k           | 256 MB |
| C4  | Active transfer of a single blob of size S                       | S ≤ 2 GB           | 256 MB |
| C5  | Node with K unreachable peers, retrying                          | K ≤ 50             | 256 MB |

Out of scope, in one sentence: the card's bullet "Blob download buffer sizing" is dropped because
#390 owns C4/C5 and PR #393 already delivers it — the blob is staged to disk and streamed through a
fixed buffer, the apply batch is flushed by staged bytes, the retry ledger is capped, and
`memory_budget_c4_blob_fetch_growth_is_flat_in_blob_size` / `memory_budget_c5_unreachable_peers_stay_bounded`
guard both (SYNC-009 / SYNC-010).

### A. Large manifest reconciliation (card bullet 1) — partially covered; C3 is not

`packages/backend/src/services/share_service.rs:298` starts `let mut incoming_manifest = Vec::new();`,
pushes every remote entry at `:385`, sorts at `:399` and moves the whole vector into the reconciler
at `:451`. The full remote manifest is therefore resident as `Vec<IncomingManifestEntry>` for the
duration of a reconcile. The existing reconciler tests stop at 10k entries
(`memory_budget_reconciler_rename_heavy`, `memory_budget_reconciler_cursor_growth`); the 100k test
that exists (`memory_budget_mirror_cursor_flat`) covers the mirror-state cursor, not the manifest
vector. Nothing exercises 100k manifest entries, which is C3's bound — and C3 is precisely the
metadata-only path: manifest plus mirror state, no blob transfer.

### B. C2 — idle node, 50 spaces, 50 distinct peers (card bullet 2) — not covered

C2 is the configuration with no test at all, and the owner settled its shape: **"all peers
reachable" means 50 distinct peer nodes**, not 50 spaces behind one peer. That reading rules out an
in-process test, because 50 app instances inside the test process would measure the harness rather
than the node under test. C2 therefore needs a **process-level** test: one node under test plus 50
peer processes, each with its own data directory, HTTP port, iroh UDP port and admin token, with
the node under test sampled from `/proc/<pid>/status`.

**Measured** on the debug binary with the existing process harness (`scripts/e2e-peers.sh`, which
already allocates per-peer ports, data dirs and tokens and drives the API over HTTP):

| Shape                                | Baseline | After   | Growth | Per space |
| ------------------------------------ | -------- | ------- | ------ | --------- |
| 50 spaces from **one** peer          | 66.8 MB  | 76.3 MB | 9.5 MB | 0.19 MB   |
| 10 spaces from **10 distinct** peers | 66.3 MB  | 71.7 MB | 5.3 MB | 0.53 MB   |

The distinct-peer shape costs **~2.8× more per space** than the single-peer shape (more
provider, trust and peer state per remote node), which is exactly why the owner's reading matters:
measuring C2 the cheap way would have reported a number that is not the configuration's cost.
Extrapolating the distinct-peer figure to the full bound: 50 × 0.53 MB ≈ **26.5 MB of growth, so
~93 MB peak — inside the 128 MB budget.** C2 passes today; the test is a guard, not a hunt for a
defect, and that is worth knowing before someone treats a passing C2 as evidence of new work.

Costs measured alongside the memory, because they decide where the test can run:

- An idle peer is **63–66 MB RSS** (mean 65.7 MB over 11 processes), so the full scenario needs
  **~3.4 GB of peer memory** on top of the node under test. That does not fit a container with a
  5 GiB limit that is already running other work, and it does fit a standard 16 GB CI runner.
- Startup is cheap: 3 peers in 0.7 s, 11 peers in 2.3 s, so 51 processes are roughly 10 s.
- Joining is cheap: `shareCreate` mean 0.098 s, `invite/redeem` mean 0.116–0.135 s, so 50 joins
  take **under 7 s** end to end.

The separate finding on the same path stands and is not fixed by any of the above:
`ReadSyncManager` (`packages/backend/src/sync/progress.rs:49`) holds three
`Arc<Mutex<HashMap<..>>>` — `tasks` keyed by `NamespaceId`, and `progress` and `event_progress`
keyed by share id. `start_or_replace` (`progress.rs:188`) inserts into `tasks`; `stop_doc`
(`progress.rs:230`) removes from `tasks` only. The only `.remove(` / `.retain(` / `.clear(` calls in
the file are those two `tasks` removals, so per-share progress state outlives its share for the
lifetime of the process — bounded by the number of shares ever started, not by the number currently
syncing. `MAX_CONCURRENT_DOWNLOADS` (default 3, `config.rs:117`) bounds provider concurrency inside
one fetch, not the number of shares syncing. A C2 snapshot of an idle node cannot see this: it
never starts and stops a share. That is why C2 needs a component test beside it, not instead of it.

### C. Projection cache rebuild (card bullet 3) — not covered

`startup.rs:213` calls `ticket_store.rebuild_projection_caches()` on every boot.
`rebuild_projection_caches` (`projection_cache.rs:54`) runs `rebuild_ticket_state_cache` (`:65`),
`rebuild_peer_state_cache` (`:76`) and `rebuild_trust_state_cache` (`:87`). Each first calls
`list_stream_ids(pattern)` (`:1130`), which materialises every matching stream id into a
`Vec<String>`, then replays the streams one at a time through `replay_ticket_stream` (`:520`),
`replay_peer_stream` (`:562`) or `replay_trust_stream` (`:809`). Each replay calls
`load_stream(stream_id, after_sequence)`, and `load_stream`
(`packages/backend/src/store/event_store.rs:115`) materialises the whole remaining stream as
`Vec<StoredEvent>`, each carrying `payload: String` and `metadata: Option<String>`.

Snapshots cap a rebuild's per-stream replay at `STORE_SNAPSHOT_THRESHOLD` (default 100 events,
`config.rs:114`), so the per-stream peak is bounded; the stream-id list is not. This is a boot-path
cost paid by every configuration, and it scales with the number of streams the node has
accumulated.

### D. Event replay for large streams (card bullet 4) — not covered

`materialize_ticket_projection` (`projection_cache.rs:558`) and
`materialize_peer_grants_for_stream` (`projection_cache.rs:1007`) call `load_stream(.., None)` —
the whole stream, ignoring snapshots — on every query that uses them. `edge_state()`
(`packages/backend/src/store/edge_projection.rs:31`) folds the entire `edge:*` log on demand:
`edge_stream_ids()` (`:20`) and then `load_stream(&stream_id, None)` per stream; it is called from
two query paths in the same file (`:66`, `:75`).

Compaction bounds age, not size. `event_stream_retention_days` (default 90, `config.rs:122`) is
the window; `compact_streams` (`event_store.rs:439`) runs two passes — `compact_terminal_streams`
(`:371`) deletes pre-snapshot events of terminal streams, and `compact_active_streams` (`:406`)
folds pre-snapshot events of non-terminal streams — but both only touch events **older than the
retention window**, and the non-terminal pass additionally requires more than
`NON_TERMINAL_COMPACTION_MIN_EVENTS` (200, `event_store.rs:262`) eligible events. A stream that
appends faster than the window accumulates is therefore bounded by its event rate times 90 days,
not by a constant, and everything inside the window is resident on a whole-stream replay.

### E. Trust state cache with many peer pairs (card bullet 6) — not covered

`TrustState.grants: HashMap<String, TrustCaps>`
(`packages/backend/src/domain/trust_reducer.rs:64-66`) grows one entry per (space, grantee) pair.
`list_all_trust_state_cache_rows` (`projection_cache.rs:908`) selects every row of
`trust_state_cache` (table defined in `sql/migrations/0001_trust_state_cache.sql`: `stream_id` PK,
`state_json`, `last_sequence`, `updated_at`), collects them into a `Vec`, and decodes each
`state_json` into a full `TrustState` with `serde_json::from_str`, so the whole trust corpus is
resident at once. Its caller is `trust_service::list_discoverable`
(`services/trust_service.rs:130`, call at `:134`), reached from `GET /api/trust/discoverable`
(`handlers/trust.rs:130`, route at `routes.rs:191`). Every request to that endpoint materialises
the whole trust corpus.

### Where each measurement attaches

Solid edges are call paths; dotted edges are the proposed measurements.

```mermaid
graph TD
  T_C3[test C3 manifest reconcile 100k]
  T_C2[test C2 idle fifty spaces]
  T_B[test read sync progress released]
  T_C[test projection rebuild many streams]
  T_D[test event replay long stream]
  T_E[test trust discoverable many grants]
  BOOT[startup rebuild_projection_caches]
  API[trust discoverable endpoint]
  A[A share_service incoming_manifest Vec]
  B[B ReadSyncManager progress maps]
  C[C list_stream_ids and per-stream replay]
  D[D load_stream whole stream and edge_state fold]
  E[E list_all_trust_state_cache_rows]
  BOOT --> C
  C --> D
  API --> E
  T_C3 -.-> A
  T_C2 -.-> B
  T_C2 -.-> E
  T_B -.-> B
  T_C -.-> C
  T_D -.-> D
  T_E -.-> E
```

## Domain Concepts

**Reuse.** `RssSampler` (peak, baseline, growth and the two assertion helpers); the `sqlite_seed`
bulk seeders, extended only where a new table needs seeding at volume; the static
`MEASUREMENT_LOCK`, which every new test must take; the `--test memory_budget` invocation in
`package.json:41`, which new tests inherit by living in the same target; the existing convention
that a budget constant is a round MiB ceiling with the measured value recorded in a comment.

**Extend.** The nine existing tests are the reference shape. The 10k reconciler tests are the
nearest neighbours of the C3 test; `memory_budget_mirror_cursor_flat` shows the 100k seeding
pattern the C3 test reuses.

**Introduce.** One test per uncovered area: two configuration tests (C2, C3) and four component
tests (B, C, D, E). Area A is the C3 configuration's own code path, so the C3 test is its test.
Names follow the `memory_budget_c<N>_…` prefix PR #393 introduced for configuration tests.

**Business rules.**

- The #391 table is the ceiling: C2 ≤ 128 MB peak, C3 ≤ 256 MB peak. A component budget can never
  exceed the configuration that contains it.
- Measure before bounding. Every new test first reports its measured peak or growth; the budget
  constant is set from that measurement, never guessed. If the measurement sits inside the
  configuration budget, the test is a guard and no production change follows. If it does not, the
  production change is a separate, named item.
- One story, per-area criteria. One PR may land several tests, but each area is checked off on its
  own.

## Coverage Matrix

| Area                              | Configuration                | Existing test                                                                                   | Gap                                                                                                                                | Proposed test                                         | Budget source                                                                     |
| --------------------------------- | ---------------------------- | ----------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------- | --------------------------------------------------------------------------------- |
| A. Large manifest reconciliation  | C3 (M ≤ 100k, metadata only) | `memory_budget_reconciler_rename_heavy`, `memory_budget_reconciler_cursor_growth` (10k entries) | Nothing at 100k; whole manifest resident as a `Vec` (`share_service.rs:298`–`:451`)                                                | `memory_budget_c3_manifest_reconcile_100k_entries`    | Peak ≤ 256 MB from #391 C3; growth constant to be measured                        |
| C2 idle node, 50 distinct peers   | C2 (N ≤ 50, peers reachable) | none                                                                                            | No configuration test; needs a process-level harness (50 peer processes), not an in-process one                                    | `memory_budget_c2_idle_fifty_distinct_peers`          | Peak ≤ 128 MB from #391 C2; measured ~93 MB, so the row is readable directly      |
| B. Sync session state growth      | C2                           | none                                                                                            | `progress` / `event_progress` never pruned (`progress.rs:49`, `:230`)                                                              | `memory_budget_read_sync_progress_released_on_stop`   | To be measured: residual growth after start/stop of N ≤ 50 shares                 |
| C. Projection cache rebuild       | Boot path of every config    | none                                                                                            | `list_stream_ids` materialises every id (`projection_cache.rs:1130`); per-stream `load_stream` (`event_store.rs:115`)              | `memory_budget_projection_cache_rebuild_many_streams` | To be measured: boot rebuild growth over a seeded stream count; ≤ C2 headroom     |
| D. Event replay for large streams | C2 / C3 (long-lived node)    | none                                                                                            | `load_stream(.., None)` on query paths (`:558`, `:1007`) and `edge_state()` full fold; compaction is age-bounded, not size-bounded | `memory_budget_event_replay_long_non_terminal_stream` | To be measured: growth for one stream well beyond `STORE_SNAPSHOT_THRESHOLD`      |
| E. Trust state cache, many pairs  | C2                           | none                                                                                            | Whole `trust_state_cache` decoded per `GET /api/trust/discoverable` (`projection_cache.rs:908`)                                    | `memory_budget_trust_discoverable_many_grants`        | To be measured: growth per request over 50 spaces × a Canvas-chosen grantee count |
| Blob download buffer sizing       | C4                           | PR #393                                                                                         | Delivered by #390 / PR #393                                                                                                        | — (out of scope)                                      | #391 C4, owned by #390                                                            |

## Strategic Approach

Three ways to close the gaps:

**(a) One test per configuration.** Add C2 and C3 tests that build the whole configuration and
assert the #391 peak. This proves the number the initiative cares about, but a configuration test
only sees process peak. It cannot attribute a regression to a structure, it hides a slow leak
behind a generous ceiling (B's unpruned maps grow with shares ever started; an idle C2 snapshot
does not start and stop shares), and it never exercises surfaces that are not on the idle path —
the trust endpoint (E) and query-time replay (D) are request-driven.

**(b) One test per component surface.** Add a growth test for each of A–E. Each test is precise
and cheap to diagnose, but no test answers "does C2 or C3 fit its budget", which is the question
the initiative's verification log asks.

**(c) Hybrid.** Configuration tests for C2 and C3 (asserting the #391 peak) plus component growth
tests for the four structures that are unbounded or request-scoped: B's progress maps, C's
stream-id list and rebuild, D's whole-stream replay and `edge_state()` fold, and E's whole-corpus
decode. A needs no separate component test because the manifest vector is the C3 path.

The two configuration tests do not share a harness. C3 stays in `memory_budget.rs` (in-process,
`RssSampler`, the existing shape). C2 cannot: 50 distinct peers means 50 processes, so it extends
the process harness (`scripts/e2e-peers.sh` already allocates per-peer ports, data dirs and tokens)
and samples the node under test from `/proc/<pid>/status`. That is a second, heavier harness in the
same card.

**Cadence, decided by the owner: C2 runs periodically for now, not in CI.** The measured costs
above are the reason — ~3.4 GB of peer memory is affordable on a runner but does not belong in a
per-batch job while the repository is private and Actions minutes are the binding constraint. The
revisit is tied to a named trigger rather than a date: **once the repository is public** (#190) the
cadence question reopens, together with the heavy-suite cadence that #262 already parks on the same
event — a nightly or weekly `schedule:` run is the likely shape, and C2 would join it. Until then
C2 is an occasional run recorded in #391's verification log, and the Canvas must state the command
that runs it rather than assuming CI.

**Recommendation: (c).** A configuration test answers whether the budget holds for the
configuration as defined; a component test answers whether a structure scales with an input the
configuration does not exercise (shares ever started, stream length, request count, grantee
count). The structures in B–E are exactly the ones whose cost depends on such inputs, so only a
component test can see them; and only a configuration test can be read against the #391 table.
This is also the shape PR #393 already chose for C4/C5 (configuration-named tests whose
assertions target the bounded structure), so the suite stays consistent.

## Proposed Acceptance Criteria

Paste-ready for the #153 issue body. Every test lives in `packages/backend/tests/memory_budget.rs`,
is `#[ignore]`, takes `MEASUREMENT_LOCK`, uses `RssSampler`, and carries a `Spec:` annotation.
"Measured" budgets are round MiB ceilings above the measured value, with the measured value in a
comment next to the constant.

- [ ] **C3 / A — large manifest reconciliation.** `memory_budget_c3_manifest_reconcile_100k_entries`
      seeds a 100k-entry remote manifest (metadata only, no blob transfer) and reconciles it through
      the `share_service` path. Asserts peak ≤ 256 MB (#391 C3) and a growth constant set from the
      measurement. Evidence: the test, the measured peak and growth in the PR description and the
      constant's comment.
- [ ] **C2 — idle node, 50 distinct peers.** `memory_budget_c2_idle_fifty_distinct_peers` starts 50
      peer processes plus the node under test through the process harness, has each peer own one
      space and the node under test join all 50, then idles and samples the node under test from
      `/proc/<pid>/status`. Asserts peak ≤ 128 MB (#391 C2) and per-space growth ≤ 1 MB.
      Measured baseline for the assertion: 0.53 MB per space from a distinct peer, ~93 MB projected
      at 50, so the budget holds today and the test is a guard. Evidence: the test, the measured
      peak and per-space growth, and the peer count actually started.
      **Cadence, decided by the owner:** periodic for now, **not** in CI. 51 processes at ~65 MB each
      need ~3.4 GB of RAM, which does not fit a 5 GiB container already serving other work and does
      not belong in a per-batch job while the repo is private and Actions minutes are the binding
      constraint. It rejoins the CI question **once the repository is public** (#190), alongside the
      heavy-suite cadence #262 parks on the same event (nightly or weekly `schedule:` run). Until
      then it is an occasional run recorded in #391's verification log, and the Canvas must name the
      command that runs it rather than assuming CI.
- [ ] **B — sync session state.** `memory_budget_read_sync_progress_released_on_stop` starts and
      stops sync for up to 50 shares through `ReadSyncManager` and measures residual growth after
      all are stopped. Budget: to be measured. Evidence: the measured residual growth and the
      sizes of `progress` / `event_progress` after `stop_doc`.
- [ ] **C — projection cache rebuild.** `memory_budget_projection_cache_rebuild_many_streams` seeds
      ticket, peer and trust streams and runs `rebuild_projection_caches`. Budget: to be measured,
      and must fit inside the C2 headroom. Evidence: measured growth and the seeded stream count.
- [ ] **D — event replay for long streams.** `memory_budget_event_replay_long_non_terminal_stream`
      seeds one non-terminal stream well beyond `STORE_SNAPSHOT_THRESHOLD` and an `edge:*` log, then
      drives `materialize_ticket_projection` / `materialize_peer_grants_for_stream` and the
      `edge_state()` fold. Budget: to be measured. Evidence: measured growth and the seeded event
      counts.
- [ ] **E — trust discoverable corpus.** `memory_budget_trust_discoverable_many_grants` seeds
      `trust_state_cache` for 50 spaces with a grantee count chosen in the Canvas and recorded in
      the test, then calls `trust_service::list_discoverable`. Budget: to be measured. Evidence:
      measured growth per call and the seeded row and grant counts.
- [ ] **Over-budget follow-ups.** For any area whose measurement exceeds its configuration budget
      (or whose growth scales with an input the configuration does not bound), a linked follow-up
      issue names the production change (e.g. pruning progress maps in `stop_doc`, paging the trust
      corpus, bounding whole-stream replay). The test PR does not carry the production change.
      Evidence: the linked issue, or a sentence in the PR stating that every area measured inside
      its budget.
- [ ] **Documentation reconciliation.** `docs/07-testing-strategy.md` (§ around lines 110–115)
      lists every test in the suite instead of four components, states that the suite runs on the
      default branch only, and drops the "15% tolerance" claim — the constants do not encode a
      fixed tolerance (the block comment above them claims one, while the name-map constants
      document a ~20% allowance and the reconciler constants document none). The legacy analysis
      `spdd/analysis/GGQPA-XXX-202507021400-[Analysis]-backend-memory-budget-testing.md` gains a
      `## Status` block, and the Canvas
      `spdd/prompt/GGQPA-XXX-202507021430-[Feat]-backend-memory-budget-testing.md` no longer says
      Phase 3 (CI) is deferred. Evidence: the diff of those three files.
- [ ] **Initiative log.** #391's verification log gains a row recording the C2 and C3 results.

## Risks & Gaps

**Loopback RSS is not a live host.** An in-process test on loopback cannot reproduce a live
node's per-attempt cost; PR #393 hit this for C5 and asserted attempt counts instead of trusting
RSS alone. The C2 test has the same exposure (reachable peers on loopback are cheaper than real
ones), so its result is a lower bound and should be cross-checked against a live-node measurement
in #391's log, the way C1 was (34 MB).

**Default-branch-only suite.** `ci.yml:270` keeps the memory suite off pull requests, so a
regression in any area above is caught only after merge. Changing that is a separate decision for
the owner — Actions minutes are scarce in this repository and CI workflows are not modified
unasked. This card documents the gate; it does not change it. C2 is outside CI entirely for now
(see the cadence decision above), so the two questions — should the in-process suite run on PRs, and
should C2 join a scheduled run — are separate and neither is answered here.

**Serial execution.** `MEASUREMENT_LOCK` serialises every memory test because RSS is process-wide.
Six more tests lengthen the suite's wall time linearly; seeding at 100k must stay
single-transaction (`sqlite_seed`) to keep that cost in the seed, not in the measurement.

**Whole-stream replay may be the right design.** `load_stream` materialising a whole stream is
reasonable for short streams, and snapshots already cap the rebuild path. The measurement for C
and D must decide whether a rewrite (streaming or paging) pays for itself; a test must not force a
change that costs more complexity than the memory it saves.

**Process baseline.** Configuration tests measure a test process, not the shipped binary; the
harness and seeded fixtures contribute to the baseline. The C2 test measures a real binary in its
own process (so its number is the same kind as C1's live 34 MB), but the 50 peer processes around
it cost ~3.4 GB, which is the constraint that decides where it runs. The C3 assertion is against
peak in an in-process test, so the Canvas must state how that baseline is taken and whether
fixtures are built before sampling.

**Unknown component budgets.** B–E have no budget until measured. That is the method, not a gap in
the analysis, but it means the final constants are only known once the tests exist.

## Ready-for-Canvas Checklist

- [x] Scope bounded: C2, C3 and surfaces A–E; C4/C5 explicitly out (#390 / PR #393).
- [x] File collision with PR #393 recorded; the card is `blockedBy` #390 and branches after it
      merges.
- [x] Every area anchored to code on `476b4ec`.
- [x] Every area mapped to a #391 configuration and a budget source.
- [x] Approach chosen (hybrid) with rejected alternatives recorded.
- [x] Acceptance criteria are per-area, named and checkable.
- [x] CI gap recorded as a finding with the owner as decision-maker; no workflow change proposed.
- [x] C2 cadence decided (periodic, outside CI) with the revisit trigger named: the repository
      going public (#190), where it joins #262's heavy-suite cadence question.
- [ ] Component budgets for B–E — open by design: set from the first measurement when the card is
      taken.
