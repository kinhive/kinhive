# User Story 16: Conflict Resolution UI

## Status

- State: Partial
- Readiness: Phase 1 complete (backend API + frontend conflict badge and list). Phases 2-3 pending.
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

- Add `POST /api/shares/:shareId/conflicts/:id/resolve` endpoint with strategy (keep_local, keep_remote, keep_both)
- Implement resolution strategies in reconciler:
  - `keep_local`: mark remote entry as resolved, keep local file
  - `keep_remote`: re-download remote blob, overwrite local
  - `keep_both`: rename local to `file.conflict.txt`, download remote as `file.txt`
- UI buttons for each resolution strategy per conflict

### Phase 3: Bulk and auto-resolution

- "Resolve all" with a default strategy
- Optional auto-resolution policy per share (e.g., "always keep newest")

## Acceptance Criteria

- [ ] Conflicts visible in UI with file path, type, and timestamps
- [ ] User can resolve individual conflicts with keep_local/keep_remote/keep_both
- [ ] Resolved conflicts removed from list; resolution recorded in event log
- [ ] Conflict count badge updates after resolution

## Scope Out

- Real-time conflict detection during sync (already handled by reconciler)
- Three-way merge for text files
- Conflict prevention (locking, CRDT text merge)
