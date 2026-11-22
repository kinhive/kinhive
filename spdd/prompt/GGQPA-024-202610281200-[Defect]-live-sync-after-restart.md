# GGQPA-024 — [Defect] Live sync for existing shares never resumes after a backend restart

<!-- prettier-ignore -->
Date: 2026-10-28
State: implemented
Supersedes: none
Spun off from: none

## Defect report

After a backend restart, live/incremental doc sync for shares that existed before the restart never resumes. Files added on the owner never reach joiners; deletions (owner-side `removed file from doc` tombstones) never apply on joiners. The joiner's mirror loop keeps reporting `Mirror sync completed` with 0/0 items indefinitely. Fresh shares created and joined in the same running process sync normally.

Log signatures: the joiner logs `iroh_docs::engine::live: sync failed origin=Connect(DirectJoin) …`, the owner logs `iroh_docs::engine::live: sync failed origin=Accept err=Aborted sync of NamespaceId(…): NotFound` for the pre-restart spaces.

## Root cause

iroh-docs tracks syncing namespaces in the live engine's in-memory `NamespaceStates`; a namespace only accepts sync requests after `doc.share()` (ticket issuance) or `doc.start_sync()` (join redemption) has run in the current process, and that state does not survive a restart. The startup path re-imports and `start_sync`s joined shares (`resume_joined_doc_syncs`) and restores watchers plus read-sync workers for all spaces, but never re-registers owned shares — their only registration came from `doc.share()` when a ticket was issued before the restart. The live engine therefore rejects every incoming sync request for those namespaces with `AbortReason::NotFound`, and incremental adds and tombstone deletes never replicate.

## Fix

`resume_local_doc_syncs()` walks `docs.list()` at startup and calls `doc.start_sync()` for every locally known space, restoring exactly the live-sync state that ticket issuance establishes at creation time.

## Acceptance

- A regression test restarts the owner of an existing share and asserts that a post-restart incremental add and a deletion both propagate to the joiner.
- A second test restarts both peers and asserts the same.
- `cargo fmt --check`, `cargo clippy --tests -- -D warnings`, `pnpm test:backend`, `pnpm lint`, `pnpm format:check`, `pnpm check:openapi:generated` stay green.

## Out of scope

- Live two-host verification (done on the PR before merge).
