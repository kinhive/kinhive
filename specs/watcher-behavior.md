# Spec: Watcher Behavior

> Living specification — always reflects current expected behavior.
> Updated in the same PR that changes behavior.

## § Watcher Architecture

<!-- Informed by: [User-story-5], [User-story-11] -->

`WatcherManager` manages one background task per watched Space:

- Each watcher monitors a Space's root path for filesystem changes
- Watchers are keyed by `NamespaceId` (Space identity)
- Starting a watcher for an already-watched Space stops the old watcher first

## § OS-Native Watching with Polling Fallback

<!-- Informed by: [User-story-10] -->

Each watcher attempts OS-native file watching first:

1. Uses the `notify` crate for OS-level filesystem events
2. Debounces events with a 500ms window
3. If OS-native watching fails (unsupported filesystem, permission error), falls back to polling with a warning log
4. Polling uses adaptive backoff: starts at 10 seconds (`WATCHER_POLL_MIN_SECS`), backs off to 120 seconds (`WATCHER_POLL_MAX_SECS`) when idle, resets to minimum on detected changes
5. Polling scans are serialized — the next poll waits for the previous scan to complete

## § Change Detection

<!-- Informed by: [User-story-5] -->

On detected changes, the watcher:

1. Scans the Space's root directory recursively
2. Computes BLAKE3 content hashes for each file
3. Compares against the current iroh document state
4. Writes new or changed entries to the iroh document
5. Records tombstones for deleted files

## § Ignore Patterns

<!-- Informed by: [User-story-10] -->

> **Not implemented.** No ignore filter exists today: every file under the root syncs, except
> the reserved local-only names of DOC-KEY-012 (`specs/sync-reconciliation.md`). Whether to
> delete this section or implement it is open (Story 109).

The watcher respects ignore patterns:

- System files and directories are excluded (e.g., `.DS_Store`, `Thumbs.db`)
- Hidden files (starting with `.`) may be included or excluded per configuration
- The watcher configuration is per-Space

## § Watcher Lifecycle

<!-- Informed by: [User-story-5], [User-story-11] -->

- **Start**: when a Write-capable Space is created or joined with a root path
- **Stop**: when a Space is removed
- **Restore**: on application startup, all Write-capable Spaces with persisted root paths get watchers restored

## § Mount Validation

<!-- Informed by: docs/05-project-structure-and-guidelines.md, specs/ui-components.md -->

Before starting a watcher, the root path is validated:

- System mount points are rejected (both for share source and download target)
- Mount descriptors are loaded from the system to identify protected paths
- Path validation uses `fs::validate_root_path()` with a purpose parameter

## § Watcher Origin Tracking

<!-- Informed by: [User-story-5], [User-story-11] -->

After successfully writing file content and metadata to the iroh document, the watcher also persists the entry in `mirror_state`:

- **File ingest**: After `doc.set_bytes()` succeeds, the watcher queries the entry back from the document to obtain the exact content hash and timestamp, then calls `mirror_state.upsert_entry()` with `PathKind::Mirrored`.
- **File removal**: After `doc.del()` succeeds, the watcher calls `mirror_state.delete_entry()`.
- This prevents the read-sync reconciler from redundantly re-downloading files that the watcher itself just pushed.
- The watcher and read-sync share the same `MirrorStateStore` instance via `Arc`.

### Initial Scan Gate

`WatcherManager::start_watcher()` returns a readiness handle for the initial
baseline scan:

- OS-native watchers signal readiness after the startup `full_scan()` completes.
- Polling fallback watchers signal readiness after the first `incremental_scan()` completes.
- Starting an already-active watcher returns an already-ready handle.

Write-capable Spaces with local roots await this readiness before read-sync is
started. That guarantees `mirror_state` is populated with files that already
exist locally before the first read-sync reconciliation pass considers remote
document entries.
