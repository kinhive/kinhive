# Kinhive Backend

High-performance Rust backend for peer-to-peer file synchronization using Iroh.

## Quick Start

```bash
# Build
cargo build --manifest-path packages/backend/Cargo.toml

# Run tests
cargo test --manifest-path packages/backend/Cargo.toml

# Start dev server
WEB_PORT=3000 BACKEND_STATS_PORT=46815 IROH_DATA_DIR=.data/iroh pnpm dev:backend
```

## Architecture

The backend is organized into specialized modules, each with clear responsibilities:

### Core Modules

| Module | Purpose | Location |
|--------|---------|----------|
| **`sync`** | Read-only mirror sync lifecycle (progress tracking, task management) | `src/sync/` |
| **`fs`** | Filesystem watching and operations | `src/fs/` |
| **`reconciler`** | Sort-merge reconciliation engine (diff + apply planning) | `src/reconciler.rs` |
| **`mirror_state`** | SQLite persistence for mirror entries, conflicts, and config | `src/mirror_state.rs` |
| **`watcher`** | Filesystem change detection (polling-based, OSmtarget for `notify` crate) | `src/fs/watcher.rs` |
| **`auth`** | Endpoint authentication hooks | `src/auth.rs` |
| **`permissions`** | Peer permission grants | `src/permissions.rs` |
| **`trusted_peers`** | Persisted peer allowlist | `src/trusted_peers.rs` |

### HTTP API

All endpoints are implemented directly in `src/lib.rs`. See function documentation for each handler:

- `POST /api/shares` — Create new share
- `GET /api/shares` — List shares
- `POST /api/shares/:id/join` — Join an existing share (subscribe)
- `POST /api/shares/:id/write` — Write file to shared doc
- `GET /api/shareSyncProgress?shareId=<id>` — Poll read-only sync progress
- `GET /api/node-info` — Get node identity and stats
- `GET /api/trusted-peers` — List whitelisted peers

## Synchronization Flow

### Write-owned shares (WatcherManager)

```
User creates new share
         ↓
WatcherManager polls filesystem every 2s
         ↓
Detects changes (add/mod/del)
         ↓
Syncs via iroh docs (file: + meta: keys)
         ↓
Peer downloads via iroh P2P
```

### Read-only subscriptions (ReadSyncManager)

```
User joins share with rootPath
         ↓
share_join handler:
  1. Persists mirror config (in SQLite)
  2. Calls sync_read_mirror_once() immediately
  3. Calls start_read_sync_background()
         ↓
Background loop (every 3s):
  1. Scan local dir → detect collisions
  2. Fetch manifest from peer
  3. Plan reconciliation (sort-merge)
  4. Apply plan via single spawn_blocking thread
  5. Report progress every 750ms
         ↓
User polls /api/shareSyncProgress (show to UI)
```

## Data Flow

### File content storage

- **Owner writes**:
  - User: `POST /api/shares/:id/write` with file path + content
  - `WatcherManager` periodically syncs changes to iroh docs
  - Keys: `file:<path>` (content), `meta:file:<path>` (metadata)

- **Subscriber receives**:
  - `ReadSyncManager` fetches `file:*` entries via `doc.get_many()`
  - `Reconciler` plans filesystem apply operations
  - All FS ops execute in single `tokio::task::spawn_blocking` call
  - Per-file errors recorded as `ConflictKind::FileSystemApplyError` (fault-tolerant)

### Persistence

- **Mirror state**: `MirrorStateStore` in SQLite
  - `mirror_entries` — tracked files + hashes
  - `sync_conflicts` — collision/error records
  - `read_mirror_configs` — subscribed shares + root paths
  
- **Trusted peers**: `TrustedPeersStore` in JSON (`trusted_peers.json`)

- **Permissions**: `PermissionStore` in JSON (`permissions.json`)

## Key Algorithms

### Sort-Merge Reconciliation

**Purpose**: Detect renames, create a plan of operations (Create/Update/Delete/Rename).

**File**: `src/reconciler.rs`

**Features**:
- O(1) per-step memory (streaming cursor, no materialization)
- Detects file renames via delete→create detection with buffering
- Configurable rename detection threshold
- Fault-tolerant: emits reconciliation conflicts without stopping

**Usage**:
```rust
use backend_rs::reconciler::{plan_reconciliation_from_cursor_with_config, ReconcilerConfig};

let plan = plan_reconciliation_from_cursor_with_config(
    share_id,
    mirror_state.mirrored_entries_cursor(&share_id, 2048)?,
    incoming_manifest.into_iter(),
    local_extras,
    ReconcilerConfig::default(),
)?;

for action in plan.actions {
    match action {
        ReconciliationAction::Create { relative_path, content_hash, .. } => { /* sync */ },
        ReconciliationAction::Rename { from_path, to_path, .. } => { /* rename */ },
        // ...
    }
}
```

### Filesystem apply

**Purpose**: Execute a batch of filesystem operations efficiently.

**Pattern**: Async fetch all bytes → single `spawn_blocking` for all FS ops → async DB updates.

**File**: `src/lib.rs::sync_read_mirror_once` (lines ~650-950)

**Key design**:
- Pre-fetch all blob content while async (network I/O)
- Bundle into `Vec<FsApplyWork>`
- Execute **all** `std::fs::*` calls in one `tokio::task::spawn_blocking` block
  - No thread switching per-file
  - Predictable resource usage
  - Single OS thread handles all I/O
- Process results asynchronously for DB updates

**Error handling**:
- Per-file errors: record as conflict, continue
- Rename failures: fallback to write + delete
- NotFound on delete: silently succeed (idempotent)

## Testing

### Unit tests
```bash
cargo test --manifest-path packages/backend/Cargo.toml --lib
```

Covers:
- Sort-merge reconciliation (7 tests)
- Auth hooks (8 tests)
- Mirror state persistence (4 tests)
- Permission grants (2 tests)

### Integration tests
```bash
cargo test --manifest-path packages/backend/Cargo.toml --test api
```

Covers:
- Full HTTP API workflows
- End-to-end read-only sync with progress tracking
- Write-owned shares with file watchers
- Peer allowlisting

## Important Constraints

### Memory

- `ReconcilerConfig::default()`: 1000 files in rename buffer (tunable)
- `MirrorEntryCursor`: 2048-item batch size (tunable)
- Background tasks: 1 per document (negligible per-doc overhead)

### Performance

- Filesystem polling: 2s interval (`WatcherManager`)
- Read-mirror background sync: 3s interval (`ReadSyncManager`)
- Progress updates throttled: 750ms min interval
- Blob fetch timeout: 2s per attempt, 50 attempts max (100s total)

### Semantics

- **Write conflicts**: Incoming (shared) files block local extra files
- **Filesystem errors**: Recorded as conflicts, sync continues
- **Resumable**: Config persisted; sync survives restarts
- **Uncertain P2P**: Blob transfers may stall; retries handle transient failures

## Future Work

### Planned (see `/todos/*.md`)

1. **Notify crate integration** (`/todos/notify-integration.md`)
   - Replace polling with OS-native events
   - Reduce latency from 2s to ~100ms
   - Phase: After modularization stabilizes

2. **Phase 2 modularization**: Extract functions
   - `sync/runner.rs` — `sync_read_mirror_once`, `start_read_sync_background`
   - `sync/apply.rs` — FS apply logic with abstracted `FileSystem` trait
   - `http/` — Route handlers by concern (share.rs, read_sync.rs, peer.rs, etc.)
   - `storage/` — Schema + migration management

3. **Advanced features**
   - Progress percentage + ETA buckets
   - Sync history (last successful, last error)
   - On-demand sync trigger (`POST /api/sync-run-now`)
   - Selective file sync (ignore patterns)

## Development Workflow

### Build & run locally
```bash
# Full stack (backend + web on dev ports)
pnpm dev:all

# Backend only
pnpm dev:backend

# Watch mode
cargo watch -x 'build --manifest-path packages/backend/Cargo.toml'
```

### Testing
```bash
# All tests
pnpm test:e2e

# Or manual control
WEB_PORT=3001 BACKEND_STATS_PORT=46816 pnpm exec playwright test
```

### Code style
- Formatting: `cargo fmt`
- Linting: `cargo clippy`
- Biome for TypeScript (web frontend)

## Files at a glance

```
packages/backend/src/
├── lib.rs                       # App factory, HTTP routes, sync loops
├── sync/
│   ├── mod.rs                   # Module definition + architecture docs
│   └── progress.rs              # SyncProgress, ReadSyncManager, ProgressThrottle
├── fs/
│   ├── mod.rs                   # Filesystem operations module
│   └── watcher.rs               # WatcherManager, polling loop
├── reconciler.rs                # Sort-merge reconciliation engine
├── mirror_state.rs              # SQLite: entries, conflicts, read configs
├── auth.rs                      # Endpoint auth hooks
├── permissions.rs               # Peer permission grants
└── trusted_peers.rs             # Persisted allow list

packages/backend/tests/
├── api.rs                       # HTTP endpoint tests (17 tests)
├── auth_hook.rs                 # Auth system tests (5 tests)
└── mirror_reconciliation.rs    # Reconciliation logic tests (7 tests)

/todos/
└── notify-integration.md        # Migration plan for OS-native filesystem watching
```

## Contributing

When adding new features:

1. **Write tests first** — unit + integration
2. **Update module READMEs** — document your changes
3. **Follow traits** — use dependency injection for filesystem ops (future)
4. **Check constraints** — memory, latency, error recovery
5. **Document architecture decisions** — why, not just what

Questions? See the code comments and inline documentation in each module.
