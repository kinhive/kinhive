# User Story 16: Conflict Resolution UI

## Status

- State: Implemented
- Readiness: All phases complete (Phases 1-3). Bulk "Resolve All" with keep_local/keep_remote strategy implemented. Auto-resolution policy per share deferred (no use case yet).
- Priority: Medium (UX gap)

## Problem

The backend records sync conflicts in the `sync_conflicts` table (mirror_state) when files can't be reconciled — e.g., both sides modified the same file, hash mismatches, or write errors. These conflicts are invisible to the user. There is no UI to view, understand, or resolve them.

## Business Value

Users need confidence that sync is working correctly. Silent conflicts erode trust. Showing conflicts and offering resolution options (keep local, keep remote, keep both) is essential for a file sync tool.

## Scope

### Phase 1: Conflict visibility

- [x] Add `GET /api/shareConflicts?shareId=X` endpoint returning conflict list with metadata (path, kind, details)
- [x] Display conflict badge/count on share cards in the Folders tab
- [x] Show conflict list in the share details modal

### Phase 2: Conflict resolution actions

- [x] Add `POST /api/shareConflicts/resolve` endpoint with strategy (keep_local, keep_remote, keep_both) — `ConflictResolveInput` / `ConflictResolveResponse` types
- [x] Implement resolution strategies in `share_service::resolve_conflict()`:
  - `keep_local`: mark conflict resolved, keep local file
  - `keep_remote`: re-download remote blob via `apply_remote_content()`, overwrite local
  - `keep_both`: rename local to `file.conflict.ext`, download remote as original path
- [x] UI buttons for each resolution strategy per conflict in ShareDetails.tsrx

### Phase 3: Bulk and auto-resolution

- [x] "Resolve All" with keep_local or keep_remote strategy — `POST /api/conflicts/resolve-all` endpoint + frontend buttons
- [ ] Optional auto-resolution policy per share (deferred — no active use case)

## Acceptance Criteria

- [x] Conflicts visible in UI with file path, type, and timestamps
- [x] User can resolve individual conflicts with keep_local/keep_remote/keep_both
- [x] Resolved conflicts removed from list; resolution recorded in activity log (`ConflictResolved` event kind)
- [x] Conflict count badge updates after resolution (mutation policy invalidates `shareConflicts` cache key)

## Scope Out

- Real-time conflict detection during sync (already handled by reconciler)
- Three-way merge for text files
- Conflict prevention (locking, CRDT text merge)
