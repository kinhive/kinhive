# `sync` module — Read-only mirror synchronization

Manages the complete lifecycle of read-only (subscriber) mirror synchronization: spawning background tasks, tracking progress, and coordinating with the reconciliation engine and filesystem operations.

## Overview

When a peer joins a share as a subscriber, they enter "read-only" mode. The `sync` module:

1. **Tracks state** — progress snapshots per share (`SyncProgress`)
2. **Manages tasks** — spawns/stops background sync loops (`ReadSyncManager`)
3. **Throttles updates** — rate-limits progress reports to UI (`ProgressThrottle`)

The actual sync work (fetching, planning, applying) happens in `lib.rs::sync_read_mirror_once()` and is **not** part of this module yet. This separation will improve in **Phase 2 modularization** when we extract runner functions.

## Architecture

```
ReadSyncManager
├── tasks: HashMap<NamespaceId, JoinHandle>
│   └── One long-lived Tokio task per document
│       └── Loop: call sync_read_mirror_once() every 3s
└── progress: HashMap<share_id, SyncProgress>
    └── Snapshots for HTTP API consumers

ProgressThrottle
└── Rate-limit gate (750ms min interval)
    └── Prevents flooding DB/API with redundant updates
```

## Key Types

### `SyncProgress`

Exported to HTTP API consumers via `GET /api/shareSyncProgress?shareId=<id>`.

```rust
pub struct SyncProgress {
    pub share_id: String,
    pub phase: String,                       // "discovering-local-state" | "fetching-manifest" | "applying-plan" | "completed" | "error"
    pub processed_items: u64,                // Files written so far
    pub total_items: Option<u64>,            // Total files to sync (if known)
    pub updated_at: std::time::SystemTime,
    pub message: String,                     // "Syncing 42 files..." etc
    pub is_error: bool,
}
```

### `ReadSyncManager`

Manages background task lifecycle and progress state.

```rust
pub async fn set_progress(&self, share_id, phase, processed, total, msg)
    // Called frequently from sync loop
    // Updates in-memory progress snapshot

pub async fn get_progress(&self, share_id) -> Option<SyncProgress>
    // Called by HTTP handler to serve progress
    // O(1) lookup

pub async fn start_or_replace(&self, doc_id, async_task)
    // Spawn new sync loop for doc_id
    // Aborts any existing loop for this doc

pub async fn stop_all()
    // Graceful shutdown (called in ServerHandles::close)
```

### `ProgressThrottle`

Ensures progress updates are emitted at most once per `min_interval`.

```rust
let mut throttle = ReadSyncManager::progress_throttle(); // 750ms

for file in many_files {
    // ... process file ...

    if throttle.should_emit() {
        // Only fires every ~750ms
        set_progress(...).await;
    }
}
```

## Integration Points

### Spawning a sync task

**In `lib.rs::share_join()` handler:**

1. Validate Read capability
2. Persist mirror config: `state.mirror_state.upsert_read_mirror_root(...)`
3. Call `sync_read_mirror_once(...)` immediately (UX: show progress quickly)
4. Call `start_read_sync_background(...)` to spawn loop

**In `lib.rs::start_read_sync_background()`:**

```rust
state.read_sync.start_or_replace(doc_id, async move {
    let mut ticker = sync::ReadSyncManager::sync_interval();
    loop {
        ticker.tick().await;
        // Call sync_read_mirror_once(...) here
    }
})
```

### Reporting progress

**In `lib.rs::sync_read_mirror_once()`:**

```rust
state.read_sync.set_progress(&share_id, "discovering-local-state", 0, None, msg).await;
state.read_sync.set_progress(&share_id, "fetching-manifest", 0, None, msg).await;
state.read_sync.set_progress(&share_id, "applying-plan", processed, Some(total), msg).await;
state.read_sync.set_progress(&share_id, "completed", processed, None, msg).await;
```

### Querying progress (HTTP API)

**In `lib.rs::share_sync_progress()` handler:**

```rust
if let Some(progress) = state.read_sync.get_progress(&share_id).await {
    // Serve to client
}
```

## Phases

Each sync cycle goes through well-defined phases:

| Phase                     | Purpose                                            | Duration      | Notes                                |
| ------------------------- | -------------------------------------------------- | ------------- | ------------------------------------ |
| `discovering-local-state` | Scan local files to detect pre-existing collisions | ~10ms–1s      | Sync blocks here if tree is large    |
| `fetching-manifest`       | Fetch shared file list from peer                   | ~100ms–10s    | Network I/O; May retry if peer slow  |
| `applying-plan`           | Execute reconciliation plan (FS ops)               | ~100ms–30s    | Single `spawn_blocking` call         |
| `completed`               | Sync succeeded                                     | (final state) | Can return to start on next interval |
| `error`                   | Fatal error occurred                               | (final state) | Logged; next interval will retry     |

## Error Handling

- **Per-file errors** (e.g., write fails): Recorded as `ConflictKind::FileSystemApplyError`, sync continues
- **Name and containment hazards** (symlink refusal, names the filesystem cannot store): Recorded as not materialized in the per-share compatibility list (`GET /api/shares/{id}/compat`) with an activity event; the data stays in the doc and blob store and sync continues
- **Fatal errors** (e.g., manifest fetch fails 50 times): Sets `is_error=true`, phase=`"error"`, continues retrying
- **Transient failures** (e.g., peer timeout): Automatically retried on next 3-second tick

## Future: Phase 2 Modularization

Currently:

- ✅ This module: progress tracking + task management
- ✅ `sync/apply.rs` + `sync/apply/{outcome,dispatch,write,tests}.rs`: handle-bound filesystem apply through `SafeRoot` (temp + rename, symlink refusal, outcome classification)
- ✅ `sync/name_policy.rs` + `sync/name_map.rs`: cross-OS local name policy, collision aliases, name map
- ✅ `sync/safe_path.rs` + `sync/safe_root.rs` + `sync/wire_path.rs`: wire grammar and root containment
- ❌ `sync/runner.rs` (planned): `sync_read_mirror_once`, `start_read_sync_background`

Benefits of extraction:

- Easier to unit-test sync logic in isolation
- Clear separation of concerns
- Enable mocking filesystem for tests

## Testing

See `packages/backend/tests/api.rs::read_join_with_root_path_starts_background_sync_and_reports_progress`:

```rust
// Join a read-only share
let join_resp = client.post("/api/shares/xxx/join")
    .json(&ShareJoinInput { rootPath: Some(path) })
    .send();

// Poll progress endpoint
for i in 0..30 {
    let progress = client.get("/api/shareSyncProgress?shareId=xxx").send();
    if progress.phase == "completed" {
        break;  // Sync finished
    }
    tokio::time::sleep(Duration::from_millis(200)).await;
}
```

## See also

- **`lib.rs`** — Sync orchestration functions
- **`reconciler.rs`** — Sort-merge planning algorithm
- **`store/mirror_state/`** — SQLite persistence
