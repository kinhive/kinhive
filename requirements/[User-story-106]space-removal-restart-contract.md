# User Story 106: Space Removal Contract and Restart Semantics

## Status

State: Implemented
Readiness: Contract implemented and verified locally. `SPACE-004` (specs/space-identity.md § "Space Removal", removal × restart) is bound to `removed_space_does_not_resume_after_restart` and `removed_joined_space_does_not_resume_after_restart` (packages/backend/tests/space_removal_restart.rs). TDD red was measured on pre-fix code (both tests fail on "a removed Space must stay absent from sharesList after a restart"); green after the fix, where startup resume skips Spaces marked removed in the removal projection (`sync:` event stream → `AllSyncStopped`). Closes to Done when the PR merges.

## Story

As the owner, I want a removed Space to stay removed across a backend restart, and the spec to say exactly what removal does, so that a share I turned off never resumes syncing or reappears.

## Problem

`remove_share` (`packages/backend/src/services/share_service.rs`) disables a Space: it keeps the iroh doc, revokes Pending and Claimed tickets, revokes grants and orphaned whitelist entries, and stops the watcher and read-sync. Startup `resume_local_doc_syncs` walks `docs.list()` (`packages/backend/src/lib.rs`), which still contains removed docs. No spec row or test states whether a removed Space re-registers live sync, re-appears in `sharesList`, or restarts its watcher after a restart. `specs/space-identity.md` § Space Listing also contrasts the mirror root with a doc `meta:rootPath` that creation never writes.

## Design

1. Add a removal × restart row to `specs/space-identity.md` § Space Removal (with an ID, e.g. `SPACE-004`): after a restart a removed Space is absent from `sharesList`, has no live doc sync, no watcher and no read-sync.
2. Write the failing-first integration test: create → remove → restart (`TestNode::start_in`, persistent key) → assert all of the above.
3. If it fails, fix startup resume to skip removed Spaces (the source of truth is the `ShareRemoved` event / removal projection).
4. Trim § Space Listing to the current fallback rule without the `meta:rootPath` premise.

## Acceptance Criteria

- [x] The spec states the removal and restart contract with an ID bound to a test. (`SPACE-004`, cited by both tests in `space_removal_restart.rs`)
- [x] An integration test proves that a removed Space does not resume after a restart. (`removed_space_does_not_resume_after_restart`, with the joined-space variant `removed_joined_space_does_not_resume_after_restart`)
- [x] § Space Listing is free of the dead `meta:rootPath` premise.

## Out of Scope

Purging removed data (an explicit purge action) — a separate decision.
