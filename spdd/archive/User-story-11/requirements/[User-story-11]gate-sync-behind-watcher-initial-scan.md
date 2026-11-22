# User Story 11: Gate Sync Behind Watcher Initial Scan Completion

## Status

- State: Done
- Readiness: Verified
- Spec: specs/watcher-behavior.md
- Priority: High (data correctness concern)

## Story

As a Space owner with bidirectional sync, I want read-sync to wait until the watcher completes its initial full scan, so that remotely-pushed files are not redundantly downloaded for content that already exists locally.

## Problem

The current "Known Limitation" in `specs/watcher-behavior.md § Watcher Origin Tracking`:

> On the first sync cycle after startup, read-sync may still encounter a brief window where the watcher has not yet completed its initial full scan. Files pushed by the watcher during the full scan are tracked immediately, so subsequent sync cycles see them.

This means:

1. Application starts → watcher begins initial full scan of (potentially large) directory tree.
2. Read-sync starts concurrently → fetches manifest from remote peers.
3. Read-sync sees entries not yet in `mirror_state` (watcher hasn't scanned them yet).
4. Read-sync downloads and writes files that already exist locally with identical content.
5. Watcher then scans those same files and pushes redundant doc entries.

For large Spaces, this creates:

- Wasted bandwidth (downloading files that are already local)
- Wasted IO (writing files over themselves)
- Potential write conflicts (read-sync and watcher racing to write the same paths)
- Confusing sync progress (shows "syncing 10,000 files" when they're already there)

## Proposed Solution

Add a readiness signal from the watcher to gate read-sync startup:

```mermaid
sequenceDiagram
    participant App as Application Startup
    participant W as Watcher
    participant MS as MirrorState
    participant RS as ReadSync

    App->>W: start_watcher(doc_id, root_path)
    W->>W: Initial full scan begins
    W->>MS: upsert_entry() for each local file
    W->>W: Full scan complete
    W-->>App: Ready signal (oneshot channel)
    App->>RS: start_read_sync(doc_id)
    RS->>MS: Check mirror_state (now populated)
    RS->>RS: Only download truly new/changed files
```

### Implementation Approach

1. **Readiness channel**: `start_watcher` returns a `oneshot::Receiver<()>` (or a `WatcherHandle` wrapping it) that fires when the initial full scan completes.
2. **Startup sequencing in `lib.rs`**: For bidirectional (Write) Spaces, await the watcher readiness signal before starting read-sync.
3. **Timeout guard**: Add a configurable timeout (e.g., 60 seconds) so that read-sync isn't blocked indefinitely if the watcher encounters an error during scan.
4. **Read-only Spaces**: Not affected — they don't have watchers.

### Alternative Considered: Lazy Gate in ReadSync

Instead of blocking read-sync startup, let it start but defer the `applying-plan` phase until watcher signals readiness:

- Read-sync can begin `discovering-local-state` and `fetching-manifest` phases immediately.
- Only the `applying-plan` phase waits for watcher readiness.
- This parallelizes manifest fetching with the watcher scan.

This alternative can reduce total startup time for very large Spaces, but the implemented approach gates read-sync startup itself. That keeps the correctness boundary simpler: read-sync never observes a Write-capable Space until the watcher baseline has populated `mirror_state` or reported failure.

## Acceptance Criteria

- [x] Watcher signals readiness after initial full scan completes.
- [x] Read-sync startup waits for watcher readiness signal on Write-capable Spaces.
- [x] Timeout prevents indefinite blocking if watcher scan fails.
- [x] Read-only Spaces are not affected (no watcher, no gate).
- [x] Startup time for small Spaces is not measurably affected.
- [x] No redundant file downloads on first sync after startup.
- [x] `specs/watcher-behavior.md` § Watcher Origin Tracking "Known Limitation" removed.
- [x] `specs/sync-reconciliation.md` § Bidirectional Sync updated with startup sequencing.

## Verification

- `packages/backend/tests/api.rs::share_create_waits_for_watcher_initial_scan_before_returning` verifies `shareCreate` with an existing local file returns only after the watcher baseline records that file in `mirror_state`.
- `packages/backend/src/fs/watcher_config.rs::tests::from_env_uses_documented_defaults` verifies the documented initial-scan timeout default.
- `packages/backend/src/fs/watcher_config.rs::tests::from_env_clamps_invalid_values` verifies timeout clamping.

## Out of Scope

- Watcher progress reporting API (future enhancement).
- Incremental scan readiness (only full scan readiness is tracked).

## Related Artifacts

- `packages/backend/src/fs/watcher.rs` — `start_watcher`, initial full scan
- `packages/backend/src/sync/progress.rs` — `ReadSyncManager`
- `packages/backend/src/lib.rs` — startup sequencing
- `specs/watcher-behavior.md` § Watcher Origin Tracking
- `specs/sync-reconciliation.md` § Bidirectional Sync

## Archive

- archived: 2026-10-28
- superseded-by: specs/watcher-behavior.md
