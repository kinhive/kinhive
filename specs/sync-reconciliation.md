# Spec: Sync and Reconciliation

> Living specification — always reflects current expected behavior.
> Updated in the same PR that changes behavior.

## § Read-Only Mirror Sync Lifecycle

<!-- Informed by: reconciler.rs (historical), backend.instructions.md -->

Read-sync progresses through phases:

1. `discovering-local-state` — scanning local filesystem for existing files
2. `fetching-manifest` — downloading document entries from the owner
3. `applying-plan` — writing/deleting files per the reconciliation plan
4. `completed` — sync finished successfully
5. `error` — sync failed (with error message)

Per-file errors are recorded as conflicts (fault-tolerant — sync continues for other files).

## § Bidirectional Sync

<!-- Informed by: [User-story-5], [User-story-11] -->

For Write-capable Spaces, bidirectional sync combines:

1. **Watcher** (local→doc): monitors filesystem for changes, writes entries to the iroh document, and records each write in `mirror_state` to prevent read-sync from re-downloading its own writes (see `specs/watcher-behavior.md § Watcher Origin Tracking`)
2. **Read-sync** (doc→local): pulls remote document changes to local filesystem

When a Write-capable Space is created, joined, or restored at startup with a
root path, the watcher starts first and reports when its initial baseline scan
has completed. Read-sync is started only after that readiness signal succeeds,
bounded by the configured watcher initial-scan timeout. This prevents read-sync
from downloading files that already exist locally but have not yet been recorded
in `mirror_state` by the watcher baseline.

Read-only Spaces are not gated because they do not run a local→doc watcher.

## § Watcher Behavior

<!-- Informed by: [User-story-5], [User-story-10] -->

The `WatcherManager` spawns one background task per document:

- First attempts OS-native file watching (via `notify` crate) with 500ms debounce
- Falls back to polling every 2 seconds if OS-native watching fails
- Watches the Space's root path recursively
- On detected changes: scans directory, computes file hashes, writes new/changed entries to the iroh document

## § Reconciliation (LWW Conflict Resolution)

<!-- Informed by: spdd/analysis/01-content-sharing-design.md, reconciler.rs -->

iroh-docs uses CRDT semantics with Last-Write-Wins (LWW) for same key:

- Multiple adds from different peers are merged automatically
- Deletes are replicated via tombstones
- The latest timestamp wins for concurrent edits to the same key
- Both content blobs are preserved even when metadata conflicts

## § Peer Path Safety

<!-- Informed by: packages/backend/src/sync/safe_path.rs -->

Doc keys received from remote peers (`file:<path>`) are attacker-controlled and are never used as filesystem paths verbatim.

- Every manifest key is parsed into a validated relative path at ingestion. Empty paths, absolute paths and `..` segments are rejected, as are NUL bytes, backslashes and colons (Windows drive letters, NTFS alternate data streams). Rejected keys are skipped and recorded as `incoming_shared_path_blocked` conflicts.
- Manifest paths are normalized before reconciliation: `.` segments and duplicate or trailing separators are dropped, so tracked rows and manifest rows always compare equal.
- Before any filesystem operation in the apply step (create/update/delete/rename) the path is validated again and resolved under the mirror root. Missing parent directories are created one level at a time inside the root, and a symlink that resolves outside the root blocks the operation with an error result — a rename validates both the source parent and the destination, and a failed validation never falls back to a write.
- Conflict resolution (`POST /api/conflicts/resolve`) applies the same validation before writing remote content into the mirror root.

## § Zero-Byte File Handling

<!-- Informed by: spdd/analysis/01-content-sharing-design.md, [User-story-8] -->

iroh-blobs rejects truly empty blobs. The watcher stores a 1-byte null sentinel (`\x00`) in the `file:` doc key instead. The companion `meta:file:` entry carries the truthful file size. The reader writes an empty file when the meta size is 0.

## § Sync Progress Reporting

<!-- Informed by: [User-story-12] -->

`GET /api/shareSyncProgress?shareId=X` reports:

- `phase`: current sync phase
- `processed_items` / `total_items`: progress counters
- `updated_at`: timestamp of last progress update
- `message`: human-readable status
- `is_error`: whether the sync is in an error state

Returns 404 if no sync progress exists for the given share.

## § Watcher Restoration on Startup

<!-- Informed by: [User-story-5], [User-story-11] -->

On application startup:

- All Write-capable Spaces with persisted root paths get their watchers restored
- All Read-capable Spaces with persisted mirror roots get background read-sync restarted
- This ensures sync resumes after application restart without manual intervention

## § Conflict Recording

<!-- Informed by: [User-story-16] -->

When the reconciler encounters a conflict during sync (e.g., a local file blocks an incoming shared path, or a filesystem write fails), a conflict is recorded in the `sync_conflicts` table.

### Conflict Kinds

| Kind                           | Description                                                                                                                   |
| ------------------------------ | ----------------------------------------------------------------------------------------------------------------------------- |
| `incoming_shared_path_blocked` | An incoming shared path is blocked: a local untracked file exists at the path, or the remote path is not a safe relative path |
| `filesystem_apply_error`       | A filesystem operation (create/update/delete/rename) failed                                                                   |

### Conflict Lifecycle

- Conflicts are created or updated (upserted) when detected during sync
- Conflicts are cleared when the underlying cause is resolved (e.g., local file removed)
- Only `active = 1` conflicts are visible via the API

### API

`GET /api/shareConflicts?shareId=X` returns an array of active conflicts for a share:

- `shareId`: which share the conflict belongs to
- `relativePath`: file path within the share
- `kind`: conflict type (see table above)
- `details`: human-readable description of the conflict

## § Content Provider Registry

<!-- Informed by: [User-story-14] Stage 3 -->

The `ContentProviderRegistry` tracks which peers are known to have which content
hashes for each Space. It is an in-memory data structure rebuilt from sync state
on each sync cycle — no persistence required.

### Population

During `sync_read_mirror_once()`, after fetching the manifest from the remote
document, all peers with grants for the space are registered as providers for
the manifest's content hashes. This uses `projected_peer_grants_for_share()` to
identify granted peers.

### Data Model

- Key: `(space_id, content_hash)` → Set of NodeIds
- Rebuilt on each sync cycle (not persisted)
- Thread-safe via `Arc<RwLock<...>>`

### Queries

- `providers_for(space_id, hash)` → all known providers (unfiltered)
- `stats_for_space(space_id)` → `ProviderStats { total_hashes, total_provider_entries, unique_providers }`
- `all_stats()` → stats for all spaces

### Observability Endpoint

`GET /api/contentProviders?spaceId=X` returns provider statistics:

- If `spaceId` is provided: stats for that single space
- If omitted: stats for all spaces

This endpoint is observability-only — it does not trigger any download behavior.

### Trust Filtering (Future — Stage 4)

When multi-source download is implemented (Stage 4), the registry will expose a
trust-filtered query that intersects provider sets with `can_sync_from` grants
from the directional trust model. Only peers who have explicitly granted
`can_sync_from` for the relevant space will be considered as download sources.
