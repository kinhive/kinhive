# User Story 106: Space Removal Contract and Restart Semantics

## Status

State: Defined
Readiness: Ready. Found by the Night 3 conformance audit (F-01, F-13); the spec text for the disable-not-purge cascade is already corrected. Restart behavior needs a decision and a test.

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

- [ ] The spec states the removal and restart contract with an ID bound to a test.
- [ ] An integration test proves that a removed Space does not resume after a restart.
- [ ] § Space Listing is free of the dead `meta:rootPath` premise.

## Out of Scope

Purging removed data (an explicit purge action) — a separate decision.
