# User Story 85: Restart stops live sync for existing shares

## Status

State: Done
Readiness: Both live rows verified on the two-host deployment. 2026-10-30 (master `2ba746f`, 3 restart cycles per role): joiner restarts resume sync (3 of 3) and no `Aborted sync ... NotFound` line appears in any cycle, but after each of 4 owner restarts adds to a pre-restart share did not reach the joiner within 240 s while a fresh share synced in under 2 s — the live owner-restart row became Story 103. 2026-10-31 (Story 103's watchdog fix, master `9303380`, hot-patched): the owner-restart row passes 3 of 3 cycles (adds reach the joiner within 30 s — measured <1 s / 3.5 s / 1.8 s — the down-window file and the post-restart tombstone apply, the joiner is never restarted) — evidence in Story 103's card. In-process fix shipped in PR #72 (`f48a62c`, 2026-10-28): startup re-registers live doc sync for every locally known Space (`share_service::resume_local_doc_syncs`, called from `create_app_from_endpoint`). Measured: `packages/backend/tests/joiner_restart.rs` (owner restart, joiner restart, both-restart — add and tombstone rows) green on master `7067770` on 2026-10-29 in a clean worktree (`cargo nextest`); negative check on 2026-10-28 (PR #72): the owner-restart and both-restart tests fail with the src fix reverted and pass with it; full backend suite 447 passed on 2026-10-28.

## Story

As a maintainer running Kinhive on real hosts, I want live/incremental doc sync to resume for
shares that already exist after either peer's backend restarts, so that files added or deleted
after a restart keep propagating instead of the share silently going stale.

## Problem

Measured live on the two-host deployment (2026-10-28, after the Story 67 deploy restart):

- **Symptom.** After restarting a backend, live/incremental doc sync for shares that existed
  before the restart never resumes. Files added on the owner never reach the joiner; deletions
  (tombstones registered on the owner, log line `removed file from doc`) never apply on the
  joiner. The joiner's mirror loop keeps reporting `Mirror sync completed` with 0 of 0 items.
  Stale shares stay stale for hours — the demo share went stale after the 2026-10-28 deploy
  restart.
- **Fresh shares work fine in the same process.** Create share + invite + redeem syncs the first
  file in under 10 s and a later-added file in under 10 s (Story 67 live gate, same deployment,
  same day).
- **Reproduction.** Create share `synctest` with one file on peer A, invite + redeem on peer B,
  verify both files sync; then restart peer A's backend; add a third file on A; it never arrives
  on B (checked for 90 s and longer).
- **Log signatures.**
  - Joiner side: `iroh_docs::engine::live: sync failed origin=Connect(DirectJoin) err=Failed to close connection1` — also appears in working cases, so it is not diagnostic by itself.
  - Owner side, at the joiner's startup attempt: `iroh_docs::engine::live: sync failed origin=Accept err=Aborted sync of NamespaceId(...) with PublicKey(...): NotFound` for the pre-restart spaces.

## Desired Outcome

- Restart of either peer (owner, joiner, or both) resumes live sync for existing shares within
  the normal sync loop cadence (`sync_loop_interval_secs=3`), including tombstone application.
- No `NotFound` aborts for spaces that still exist.
- Regression tests alongside `packages/backend/tests/joiner_restart.rs`, which covers the
  joiner-restart row of `specs/sync-reconciliation.md` but evidently not the resumed-live-sync
  behaviour.

## Migration Plan

1. Reproduce in an integration test first (fresh share, restart one peer's backend, assert a
   later file add and a deletion propagate) so the test fails before the fix.
2. Trace the post-restart sync resume path (`resume_joined_doc_syncs`, live-sync accept/connect
   handling) against the `NotFound` abort on the owner for pre-restart namespaces.
3. Fix the resume path so existing shares re-establish live sync on restart; keep the fresh-share
   behaviour unchanged (it is verified working).
4. Run the backend suite and the two-host reproduction against the fixed build.

## Verification

- The new regression test reproduces the defect before the fix (red) and passes after (green).
- Two-host live check: restart one backend, add a file on the owner, it arrives on the joiner
  within the sync loop cadence; delete a file, the tombstone applies on the joiner. (optional
  extra evidence — rides the next deploy)
- Owner restart, joiner restart, and both-restart cases each verified.
- `specs/sync-reconciliation.md` updated if the intended restart semantics need spelling out.

## Risks

- The restart resume path interacts with blob authorization and node identity (Stories 63/64);
  a fix that re-mints keys or bypasses auth would regress those guarantees — the persistent
  node key and deny-by-default blob auth must stay intact.
- The joiner-side `Failed to close connection1` line appears in working cases too; treating it
  as the root cause is a trap — the owner-side `NotFound` abort is the discriminating signal.
- Mirror loop's `0 of 0 items` reports success-shaped output for a stale share, which can mask
  regressions in tests that only assert the loop runs.

## Out of Scope

- UI.
- Relay configuration.
- Performance tuning.

## Acceptance Criteria

- [x] Given a share that existed before an owner backend restart, When the owner restarts and a file is added, Then live sync resumes and the file reaches the joiner within the sync loop cadence. (`owner_restart_resumes_live_sync_for_existing_share` in `packages/backend/tests/joiner_restart.rs`)
- [x] Given a share that existed before a joiner backend restart, When the joiner restarts and the owner adds a file, Then live sync resumes and the file reaches the joiner within the sync loop cadence. (`joiner_restart_resumes_doc_sync`)
- [x] Given both peers restart, When either side adds a file afterwards, Then live sync resumes and the file propagates. (`both_peers_restart_resumes_live_sync_for_existing_share`)
- [x] Given a running share with a deleted file, When either peer restarts, Then the deletion (tombstone) still applies on the joiner. (delete rows in `owner_restart_resumes_live_sync_for_existing_share`, `both_peers_restart_resumes_live_sync_for_existing_share`, and `joiner_restart_resumes_doc_sync`)
- [x] Given the defect, When a regression test is added, Then it fails before the fix and passes after. (PR #72 negative check: owner-restart and both-restart tests fail with the src fix reverted, pass with it)
- [x] Given no spaces were removed, When a peer restarts, Then no `NotFound` aborts appear for spaces that still exist. (verified by outcome: the restart tests converge live sync instead of aborting; integration tests emit no tracing, so the log line itself is not assertable in-suite)
- [x] Given `specs/sync-reconciliation.md`, When restart semantics are reviewed, Then any intended restart behaviour is spelled out (or an explicit "unchanged" note is recorded). (§ "Watcher Restoration on Startup" startup contract + the lifecycle matrix `restart` column, PR #72)
