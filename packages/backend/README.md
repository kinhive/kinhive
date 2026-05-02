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

| Module                  | Purpose                                                                   | Location                   |
| ----------------------- | ------------------------------------------------------------------------- | -------------------------- |
| **`sync`**              | Read-only mirror sync lifecycle (progress tracking, task management)      | `src/sync/`                |
| **`fs`**                | Filesystem watching and operations                                        | `src/fs/`                  |
| **`reconciler`**        | Sort-merge reconciliation engine (diff + apply planning)                  | `src/reconciler.rs`        |
| **`mirror_state`**      | SQLite persistence for mirror entries, conflicts, and config              | `src/mirror_state.rs`      |
| **`watcher`**           | Filesystem change detection (polling-based, OSmtarget for `notify` crate) | `src/fs/watcher.rs`        |
| **`auth`**              | Endpoint authentication hooks                                             | `src/auth.rs`              |
| **`permissions`**       | Peer permission grants                                                    | `src/permissions.rs`       |
| **`trusted_peers`**     | Persisted peer allowlist                                                  | `src/trusted_peers.rs`     |
| **`ticket_policy`**     | Cedar Policy authorization engine for ticket/entitlement constraints      | `src/ticket_policy.rs`     |
| **`ticket_store`**      | SQLite persistence for issued/joined tickets with migration framework     | `src/ticket_store.rs`      |
| **`entitlement_store`** | Entitlement CRUD extending `SqliteTicketStore` (claim, revoke, expiry)    | `src/entitlement_store.rs` |

### HTTP API

All endpoints are implemented in `src/lib.rs`. The full machine-readable spec is served at `/api/openapi.json`.

**Shares**

- `POST /api/shareCreate` — Create new share
- `GET /api/sharesList` — List shares
- `POST /api/shareJoin` — Join an existing share via ticket
- `POST /api/shareRemove` — Remove a share
- `GET /api/shareSyncProgress?shareId=<id>` — Poll read-only sync progress

**Tickets**

- `POST /api/shareTicket` — Issue a new ticket (with optional constraints)
- `GET /api/tickets/issued` — List issued tickets (runs expiry cleanup first)
- `GET /api/tickets/joined` — List joined tickets
- `POST /api/tickets/revoke` — Revoke a pending ticket (injects Cedar forbid policy)
- `POST /api/tickets/constraints` — Live-update constraints on a pending ticket

**Entitlements**

- `GET /api/entitlements?ticketId=<id>` — List entitlements for an issued ticket
- `POST /api/entitlements/revoke` — Revoke a specific entitlement by ID

**Node / Peers**

- `GET /api/nodeInfo` — Node identity, relay URL, addresses
- `GET /api/peers` — Known peers and session metadata
- `POST /api/peers/revoke` — Remove peer trust + permission grants
- `GET /api/sharePeers?shareId=<id>` — Peers with grants on a specific share

**Utility**

- `POST /api/validatePath` — Check a filesystem path for a given purpose
- `GET /api/mounts` — Mounted filesystem info
- `GET /api/activity` — Recent lifecycle activity events

### Ticket Policy (Cedar)

Tickets are authorized using [Cedar Policy](https://www.cedarpolicy.com/) (`cedar-policy` crate v4.9+):

**Schema** — `packages/backend/cedar/schema.cedarschema.json`  
The `Kinhive` namespace defines `Ticket`, `Entitlement`, `Share`, and `Action::Join`. The schema is embedded at compile time via `include_str!`. Both `Ticket` and `Entitlement` can be used as principals in Cedar policies.

**Constraints model** — All ticket behaviour is expressed through the `TicketConstraint` enum (`#[non_exhaustive]`):

| Constraint                      | Effect                                                   |
| ------------------------------- | -------------------------------------------------------- |
| `MaxUses { max: 1 }`            | Single-use (default), denied once `use_count >= 1`       |
| `MaxUses { max: N }`            | Limited to N joins                                       |
| _(no MaxUses)_                  | Unlimited reuse                                          |
| `ExpiresAfter { durationSecs }` | Denied once current time exceeds `created_at + duration` |

Future constraint types (IP allowlist, geo-restriction, pull-only) are added to the enum and evaluated by extending `generate_permit_policy()`. Old app instances ignore unknown variants silently (`#[allow(unreachable_patterns)]`).

**Policy lifecycle:**

1. **Issue** → `generate_permit_policy()` produces Cedar text stored in `issued_tickets.cedar_policy`; `generate_entitlement_permit_policy()` produces per-entitlement Cedar text stored in `entitlements.cedar_policy`
2. **Join** → ticket-level `evaluate_join()` runs first; if an `entitlementId` is provided, `evaluate_entitlement_join()` runs second (both must pass)
3. **Revoke** → `generate_forbid_policy()` / `generate_entitlement_forbid_policy()` appended to stored policy (Cedar's deny-overrides-permit semantics)
4. **Update constraints** → `POST /api/tickets/constraints` regenerates and replaces the ticket-level Cedar policy

```mermaid
flowchart TD
  A[shareJoin request with ticket + entitlementId] --> B{ticket issued locally?}
  B -- no --> C[Skip ticket-level Cedar check]
  B -- yes --> D[Evaluate ticket Cedar policy]
  D --> E{ticket policy allow?}
  E -- no --> F[Reject join — 403]
  E -- yes --> G{entitlementId provided?}
  C --> G
  G -- no --> H[Proceed with Iroh ticket import]
  G -- yes --> I{entitlement status valid?}
  I -- no → revoked/expired --> F
  I -- yes --> J{grantee_node_id bound?}
  J -- yes, different node --> F
  J -- yes, same node --> K[Evaluate entitlement Cedar policy]
  J -- no → first claim --> K
  K --> L{entitlement policy allow?}
  L -- no --> F
  L -- yes --> H
  H --> M[Import ticket + start sync]
  M --> N[Bind consumer + claim entitlement]
  N --> O{max uses reached?}
  O -- yes --> P[Mark ticket/entitlement claimed]
  O -- no --> Q[Keep pending]
  P --> R[Join succeeds]
  Q --> R
```

**DB migrations** — `ticket_store.rs` auto-discovers SQL migration files from `packages/backend/src/sql/migrations/` on startup, executing them in ascending version order. No manifest required.

**Adding a migration:**

1. Create `src/sql/migrations/<NNNN>_<short_name>.sql` (e.g. `0002_add_root_path_index.sql`). The leading digits (`NNNN`) are the version number; use the next unused prefix.
2. Write the SQL (prefer `CREATE TABLE IF NOT EXISTS`, `CREATE INDEX IF NOT EXISTS`, and `ALTER TABLE ADD COLUMN` for additive safety).
3. Run the migration tests locally: `pnpm test:backend:migrations`.

- No two SQL files may share the same numeric prefix — a duplicate causes an immediate startup error.
- All migration filenames must be `<leading_digits>_<anything>.sql`.
- Migrations run once and are never replayed; they are tracked in the `schema_migrations` table.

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

- **Tickets**: `SqliteTicketStore` in SQLite (`tickets.sqlite3`)
  - `issued_tickets` — issued ticket records with Cedar policy, constraints, use counts
  - `joined_tickets` — records of shares joined via ticket
  - `schema_migrations` — applied migration tracking (created by migration 0000)
  - Migrations are auto-discovered from `src/sql/migrations/*.sql` (see [Ticket Policy](#ticket-policy-cedar))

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
- Prettier + ESLint for TypeScript (web frontend)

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
