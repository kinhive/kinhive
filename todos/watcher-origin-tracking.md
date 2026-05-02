# Watcher-Origin Tracking for Bidirectional Sync

**Status**: Deferred  
**Priority**: Medium  
**Related**: Conflict-aware sync refactoring (completed doc strings in reconciler.rs)

## Problem

When both peers have Write capability, they each run a **watcher** (local→doc) and **read-sync** (doc→local). The watcher writes locally-pushed files to iroh-docs but does not record them in `mirror_state`. As a result:

1. **First-cycle redundancy**: After Peer A's watcher pushes `file:foo.txt` with hash `H1`, Peer A's read-sync sees the file in the iroh-docs manifest but has no tracked entry in `mirror_state`. It emits a `Create` action and re-downloads `H1`, writing it to disk (same content = idempotent but wasteful).

2. **One extra I/O per locally-pushed file**: The file is written by the watcher, then re-downloaded and written again during reconciliation.

## Solution (Option A: Watcher-Origin Tracking)

Have the watcher also update `mirror_state` after successfully pushing a file to the doc:

```
1. Watcher reads file from disk
2. Watcher pushes to iroh-docs (file: and meta:file: keys)
3. [NEW] Watcher computes Blake3 hash of content
4. [NEW] Watcher calls mirror_state.upsert_entry(..., PathKind::Mirrored, Some(hash), ...)
5. On next read-sync cycle, reconciler sees tracked entry with matching hash
6. Reconciler skips Create/Update → no redundant download
```

## Implementation Complexity

The watcher module would need to:

- Add `MirrorStateStore` field to `WatcherManager`
- Pass `doc_id` and `mirror_state` to `ingest_file()`, `remove_from_doc()`, `ingest_single_path()`
- Pass `mirror_state` through task closures (notify + polling branches)
- Update `full_scan()` and `incremental_scan()` signatures
- Compute Blake3 hashes on push (already have infrastructure via iroh-blobs)

This spans multiple functions and task lifecycles but is straightforward refactoring (no algorithmic changes).

## Why Deferred

1. The current implementation is **functionally correct** — the redundant first-cycle download is self-correcting and idempotent.
2. The refactoring is **localized to the watcher module** with no cross-module API changes.
3. **Testing would be needed** to verify that local-push tracking doesn't break the polling fallback or edge cases.
4. **Low user impact**: Real-world bidirectional sync is typically event-driven, and one extra scan cycle every few seconds is not a bottleneck.

## Next Steps

1. Add watcher-origin tracking when addressing performance tuning or reducing unnecessary I/O.
2. Ensure `mirror_state` cleanly removes entries when the watcher deletes files (already designed in reconciler).
3. Potentially combine with a smarter reconciliation strategy that detects ping-pong writes (future: track mtime window).

## Related Docs

- `/packages/backend/src/fs/watcher.rs` — Watcher lifecycle and push logic
- `/packages/backend/src/mirror_state.rs` — `upsert_entry()`, `delete_entry()` APIs
- `/packages/backend/src/reconciler.rs` — Conflict semantics (documented LWW behavior)
- `/tests/e2e/test_backend_e2e.test.mts` — Bidirectional sync e2e test
