# Analysis: Split the oversized modules along their real seams

## Status

- State: Active
- Readiness: split 1 of 5 implemented in the same change; splits 2–5 are separate PRs, each with
  its own before/after line counts.
- Source: GH-326 (origin: Opus 2 review §3 rows 1, 2, 9, 10, 12 and §4 module map)
- Snapshot: `main` @ `01d1500`. Every line count and anchor below was measured on that commit.

## Business Input

Five modules carry more than one responsibility each and are large enough that reading one to
change one thing is no longer tractable. The review that produced the story named the seams; this
analysis records what each file actually contains on `main` so the split follows the code rather
than the review's prose, and it fixes the order and the safety preconditions.

Measured on `main` @ `01d1500`:

| File                                                   | Lines |
| ------------------------------------------------------ | ----- |
| `packages/backend/src/services/share_service.rs`       | 2251  |
| `packages/backend/src/store/projection_cache.rs`       | 1285  |
| `packages/backend/src/domain/ticket_policy.rs`         | 849   |
| `packages/web/src/client/components/ShareDetails.tsrx` | 929   |
| `packages/backend/src/handlers/join_pipeline.rs`       | 752   |

## Linked Work Items

- GH-326 — this analysis and the five splits.
- GH-325 / PR #439, PR #441 — the prerequisite extractions (`fs/scan.rs`, `sync/apply/`); both are
  ancestors of `main` @ `01d1500`.
- GH-169 — projection-cache repository abstraction (related, not a prerequisite).
- GH-170 — join_pipeline/service consolidation (related; split 5 moves in the same direction).
- GH-436 — rewrites `ShareDetails.tsrx`; split 4 collides with it by construction.

## Constraints that decide the order

1. **`projection_cache` needs a rebuild-equivalence test BEFORE it is split.** A projection rebuild
   that disagrees with incremental state corrupts reads silently: every query answers from the
   cache, so a wrong row is indistinguishable from a right one until something downstream breaks.
   The test is a precondition, not a follow-up, and it lands in its own commit ahead of the split.
2. **`share_service` handlers keep their imports.** `handlers/shares.rs` imports
   `crate::services::share_service` and calls `share_service::create_share` and friends; the split
   keeps that path working by making `share_service` a directory module with a facade that
   re-exports exactly the 18 items that are `pub` today.
3. **`ticket_policy` moves the Cedar text byte for byte.** The policy text is the authorization
   contract; a reformat is a behaviour change waiting to happen.
4. **`ShareDetails.tsrx` collides with GH-436.** Keep split 4 small and rebase-friendly.
5. **`join_pipeline` moves toward GH-170, not away from it.** The service it extracts is
   `services/join_service.rs`, which is where GH-170 wants the logic.

## Split 1 — `services/share_service.rs` (2251 lines)

The file is one `impl`-free module of 31 top-level items. Grouping them by what they touch gives
seven cohesive modules; the review's proposed six named `mod.rs`, `lifecycle`, `invites`, `access`,
`sync_registration` and `queries`, and the sync cycle itself is large enough (563 lines) to be its
own module rather than living in `sync_registration`.

| Module                 | Items                                                                                                                                                       | Lines |
| ---------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------- | ----- |
| `queries.rs`           | `read_meta`, `read_doc_string_key`, `fetch_meta_sizes`, `list_spaces`, `resolve_space_author`, `resolve_space_author_from`                                  | 147   |
| `lifecycle.rs`         | `CreatedShare`, `create_share`, `remove_share`, `remove_materialized_mirror`, `release_share_storage`, `close_all_doc_handles`, `remove_materialized_files` | 419   |
| `invites.rs`           | `IssuedTicket`, `create_entitlement_batch`, `issue_ticket`, `extend_pending_ticket`                                                                         | 448   |
| `access.rs`            | `is_share_still_authorized`, `evaluate_share_authorization`                                                                                                 | 92    |
| `sync_registration.rs` | `rebuild_blob_share_index`, `resume_local_doc_syncs`, `start_read_sync_background`, `start_bidirectional_sync`                                              | 259   |
| `mirror_sync.rs`       | `record_unsafe_path_conflict`, `sync_read_mirror_once`, `flush_apply_batch`, `emit_sync_progress_updated_if_needed`                                         | 666   |
| `conflicts.rs`         | `resolve_conflict`, `apply_remote_content`, `make_conflict_path`, `resolve_all_conflicts`                                                                   | 270   |
| `mod.rs`               | module declarations plus the facade re-exports                                                                                                              | 43    |

Cross-module calls are four and all one-directional, so no module needs a cycle:

```
lifecycle      -> sync_registration : start_bidirectional_sync
mirror_sync    -> queries           : fetch_meta_sizes
sync_registration -> access         : is_share_still_authorized
sync_registration -> mirror_sync    : sync_read_mirror_once
```

The four helpers those edges name are private today, so they become `pub(super)`: visible to the
sibling modules, still absent from the crate's public surface. Everything that is `pub` today stays
`pub` and is re-exported by `mod.rs`, which is what keeps `handlers/shares.rs` and the 15 test
files that call `share_service::…` compiling without a single edit.

## Split 2 — `store/projection_cache.rs` (1285 lines)

One `impl SqliteTicketStore` block of 50 methods plus 11 free functions. Three responsibilities:
the schema row types and the rebuild path, the read queries, and the event-replay materializers
that turn stored events into cache rows.

| Module       | Contents                                                                   |
| ------------ | -------------------------------------------------------------------------- |
| `mod.rs`     | row structs, `ProjectionRebuildStats`, module declarations, shared helpers |
| `rebuild.rs` | `rebuild_projection_caches` and the three per-stream rebuild entry points  |
| `queries.rs` | the `projected_*` and `load_*_cache` read surface                          |
| `replay.rs`  | `project_*_stream`, `replay_*_stream`, `materialize_*`, `upsert_*`         |

A Rust `impl` block cannot span files, so each module declares its own
`impl SqliteTicketStore { … }` — the type is unchanged and every call site keeps working.

**Precondition:** the rebuild-equivalence test lands first, in its own commit. It seeds an event
log, runs the incremental path, snapshots the cache rows, wipes them, runs
`rebuild_projection_caches`, and asserts the two row sets are equal for tickets, peers and trust.

## Split 3 — `domain/ticket_policy.rs` (849 lines)

The constraint model (`TicketConstraint` and its eight helpers), the status enum, and the Cedar
engine (`TicketPolicyEngine`, `JoinContext`, `PolicyDecision`) plus a 267-line test module. The
engine is the only part that names Cedar types, so `cedar.rs` takes the engine and its tests;
`mod.rs` keeps the constraint model, the status enum and the schema constant.

## Split 4 — `components/ShareDetails.tsrx` (929 lines)

One component that renders four independent sections: the shell (header, lifecycle actions, sync
status), the tickets panel, the peers panel and the conflicts panel. The split follows
`SpaceTrustControls.tsrx`: each panel is a presentational component with a small typed props
contract, and the shell owns the state and the API calls.

The collision with GH-436 is expected: that story rewrites the same file to add the selection tree.
Split 4 stays a pure component extraction with no behaviour change so it rebases cleanly, and its
PR body says so.

## Split 5 — `handlers/join_pipeline.rs` (752 lines)

Eight numbered steps, each already a `pub async fn`, plus the sync supervisor and five timing
constants. The steps are service logic that happens to live under `handlers/`; the handler module
keeps the HTTP entry point and the types it returns, and the steps move to
`services/join_service.rs`. This is the direction GH-170 asks for, so the two stories do not fight.

## Verification

Surface: tooling.

How: per split, on the PR head — `cargo fmt --all --check`,
`cargo clippy --manifest-path packages/backend/Cargo.toml --tests -- -D warnings`,
`cargo nextest run --manifest-path packages/backend/Cargo.toml --test-threads 2` (with
`-E 'not test(stalled_sync_round_does_not_wedge_a_joined_space)'`), `pnpm check:spec-links`,
`pnpm check:spec-paths`, and for split 4 `pnpm test:frontend` plus `pnpm build:web`.

Evidence: exit codes, the `nextest` summary, and the before/after `wc -l` of every file the split
touches.

AC→check: AC1 → the share integration filters (`claim_security`, `blob_auth_security`,
`reshare_write_forward`) and `handlers/shares.rs` compiling unchanged; AC2 → the rebuild-equivalence
test existing on the branch before the `projection_cache` split commit; AC3 → the
`specs/authorization.md` bound tests and the `ticket_policy` unit tests; AC4 → `pnpm test:frontend`
and `pnpm build:web`; AC5 → `join_pipeline_tests` and `sync_session_recovery`; AC6 → the five PR
bodies.
