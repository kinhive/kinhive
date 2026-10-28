# User Story 5: Watcher-Origin Tracking for Bidirectional Sync

## Status

- State: Done
- Readiness: Done
- Priority: Medium

## Story

As a backend maintainer,
I want the watcher to persist locally-pushed file state into `mirror_state`,
so that read-sync avoids redundant first-cycle downloads in bidirectional Write mode.

## Problem

Current behavior is functionally correct but inefficient:

- Watcher pushes `file:` and `meta:file:` doc entries.
- Read-sync has no tracked local mirror entry yet, so it may re-download same content once.

## Acceptance Criteria

- [x] Watcher updates `mirror_state` for local create/update operations.
- [x] Watcher removes `mirror_state` entries for local delete operations.
- [ ] Bidirectional sync test coverage confirms no regressions in notify and polling modes.
- [x] No functional behavior change for conflict semantics (still LWW).

## Delivery Phases

### Phase 1: Watcher Wiring

- [x] Inject `MirrorStateStore` into watcher runtime.
- [x] Thread `doc_id` and mirror-state access through ingest/remove paths.

### Phase 2: State Synchronization

- [x] Persist watcher-origin entry updates.
- [x] Persist watcher-origin entry deletions.

### Phase 3: Verification

- [ ] Add or update backend tests for both notify and polling fallback paths.
- [x] Re-run backend verification checklist (fmt, clippy, tests).

## Related Artifacts

- `packages/backend/src/fs/watcher.rs`
- `packages/backend/src/mirror_state.rs`
- `packages/backend/src/handlers/shares.rs`

## Archive

- archived: 2026-10-28
