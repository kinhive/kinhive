# `fs` module — Filesystem operations and watching

Manages filesystem-related operations: detecting local file changes and syncing them into the P2P document store (owner/write mode).

## Overview

This module provides:

1. **`WatcherManager`** — Spawns background polling watchers per document
2. **Change detection** — Scans filesystem every 2 seconds, detects add/mod/del
3. **Sync to Iroh** — Automatically pushes changes into the shared document

## Architecture

```
WatcherManager
├── docs: Arc<DocsApi>
└── watchers: HashMap<NamespaceId, JoinHandle>
    └── One polling task per watched document
        └── Every 2s:
            1. Scan root_path with walkdir
            2. Compare with cached file states (size, mtime)
            3. Detect changes
            4. Write file: + meta: keys to iroh doc
            5. Delete entries for removed files
```

## Key Type: WatcherManager

### Creating and starting

```rust
let watcher = WatcherManager::new(docs_api.clone());

// Start watching a directory for doc_id
watcher.start_watcher(doc_id, PathBuf::from("/path/to/files")).await?;
```

### Methods

```rust
/// Start watching root_path for this doc_id.
/// No-op if already watching this doc_id.
pub async fn start_watcher(&self, doc_id: NamespaceId, root_path: PathBuf) -> Result<()>

/// Stop watching a specific doc_id.
pub async fn stop_watcher(&self, doc_id: &NamespaceId)

/// Stop all watchers (called during shutdown).
pub async fn stop_all()

/// Get current number of active watchers.
pub async fn active_watcher_count(&self) -> usize
```

## Data Store Schema

Files are stored in the Iroh document under two key types:

### File content

```
Key: "file:<relative_path>"
Value: <binary file content>
```

Example for file `path/to/doc.txt`:

```
"file:path/to/doc.txt" → <file bytes>
```

### File metadata

```
Key: "meta:file:<relative_path>"
Value: JSON { "size": u64, "mtimeMs": u64 }
```

Both keys are created/updated together atomically (as far as Iroh's sequential updates allow). Both are deleted when a file is removed locally.

## Polling Loop

### Current implementation

**File**: `src/fs/watcher.rs::WatcherManager`

```rust
// Every 2 seconds:
loop {
    ticker.tick().await;

    // Scan filesystem
    for entry in walkdir::WalkDir::new(root_path) {
        if !entry.is_file() { continue; }

        let rel_path = entry.path().strip_prefix(root_path)?;
        let meta = tokio::fs::metadata(entry.path()).await?;

        // Check if file changed (size or mtime)
        if cached_state.get(rel_path) != (size, mtime) {
            // Read file bytes
            let content = tokio::fs::read(entry.path()).await?;

            // Write to Iroh doc
            doc.set_bytes(author,
                Bytes::from(format!("file:{}", rel_path)),
                Bytes::from(content))
                .await?;

            // Write metadata
            doc.set_bytes(author,
                Bytes::from(format!("meta:file:{}", rel_path)),
                Bytes::from(JSON))
                .await?;

            // Cache update
            cached_state.insert(rel_path, (size, mtime));
        }
    }

    // Detect deletions (files no longer on disk)
    for rel_path in cached_state.keys() {
        if !disk.contains(rel_path) {
            // Delete from Iroh doc
            doc.del(author, Bytes::from(format!("file:{}", rel_path))).await?;
            doc.del(author, Bytes::from(format!("meta:file:{}", rel_path))).await?;

            cached_state.remove(rel_path);
        }
    }
}
```

### Performance characteristics

| Aspect                       | Value            | Notes                                         |
| ---------------------------- | ---------------- | --------------------------------------------- |
| **Polling interval**         | 2 seconds        | Tunable in `interval(Duration::from_secs(2))` |
| **Change detection latency** | ~2 seconds       | Owner sees delay before sync hits peer        |
| **CPU cost**                 | Full tree scan   | O(N) per interval; idle on no changes         |
| **Memory**                   | File state cache | O(N) where N = files in tree                  |

## Future: `notify` crate integration

**Status**: Planned (see `/todos/notify-integration.md`)

**Why**: Replace polling with OS-native events (inotify, FSEvents, ReadDirectoryChangesW)

**Benefits**:

- Latency: 2s → ~100ms
- CPU: Continuous scan → event-driven (zero when idle)
- Scalability: 1000 files / 1000+ files: no change

**Implementation sketch**:

```rust
// New file: src/fs/notify_adapter.rs
pub struct NotifyWatcher { /* ... */ }

impl NotifyWatcher {
    pub async fn watch(root_path: PathBuf) -> impl Stream<Item = FileEvent> {
        // Use notify::Watcher to watch root recursively
        // Return stream of file changes
    }
}

// Modified: src/fs/watcher.rs
pub async fn start_watcher(...) {
    #[cfg(feature = "notify")]
    {
        // Use NotifyWatcher
    }

    #[cfg(not(feature = "notify"))]
    {
        // Fallback to polling
    }
}
```

**Phase**: After Phase 1 modularization stabilizes. No changes to public API.

## Integration Points

### Starting watchers on app startup

**In `lib.rs::create_app_with_state()`:**

```rust
// After opening docs:
let watcher_manager = WatcherManager::new(docs_api.clone());

// Restore watchers for any write-owned shares
// (shares where we have Write capability):
for (doc_id, capability) in docs_api.list().await? {
    if capability != Write { continue; }

    if let Some(root_path) = read_meta(docs_api, "meta:rootPath") {
        watcher_manager.start_watcher(doc_id, PathBuf::from(root_path)).await?;
    }
}
```

### Creating shares with write access

**In `lib.rs::share_create()` handler:**

```rust
let new_doc = docs.create().await?;
watcher_manager.start_watcher(doc_id, root_path).await?;
```

### Graceful shutdown

**In `ServerHandles::close()`:**

```rust
self.read_sync.stop_all().await;
self.watchers.stop_all().await;  // ← All watchers aborted
self.endpoint.close().await;
```

## Error Handling

- **Scan errors** (e.g., dir deleted during iteration): Logged, next cycle continues
- **File read errors** (e.g., permission denied): Logged, file skipped
- **Iroh write errors** (e.g., doc closed): Logged, retry on next cycle

No fatal errors — polling loop recovers gracefully.

## Testing

**Note**: WatcherManager is heavily I/O-bound (filesystem + network). The integration test `write_joined_share_allows_runtime_writes` in `tests/api.rs` validates the happy path:

1. Owner creates share with `/tmp/xxx` as root
2. Owner writes file via `POST /api/shares/:id/write`
3. WatcherManager detects change
4. Syncs to Iroh doc
5. Subscriber receives via reconciliation + apply

In-depth unit tests are limited due to Iroh async complexity. Consider trait-based abstraction + mocking in Phase 2.

## See also

- **`lib.rs`** — HTTP endpoints for creating/joining shares
- **`sync/`** — Read-only mirror sync (subscriber-side receiving of changes)
- **`/todos/notify-integration.md`** — Planned OS-native watching migration
