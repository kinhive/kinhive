# Kinhive Backend

High-performance Rust backend for peer-to-peer file synchronization using Iroh.

## Quick Start

```bash
# Build
cargo build --manifest-path packages/backend/Cargo.toml

# Run all tests (unit + integration, ~60-90s)
pnpm test:backend

# Fast inner-loop: unit tests only (~1s)
pnpm test:backend:fast

# Integration tests only (Iroh-backed, ~60-90s)
pnpm test:backend:integ

# Start dev server
WEB_PORT=3000 BACKEND_STATS_PORT=46815 IROH_DATA_DIR=.data/iroh pnpm dev:backend
```

Optional: `IROH_BIND_PORT=<port>` pins the Iroh QUIC/UDP socket to a fixed port (see `specs/endpoint-runtime.md` § "UDP Bind Port Pinning") — needed when the host only forwards specific UDP ports (shared-IPv4 VPS hosting).

The HTTP API binds `127.0.0.1` and `::1` at `BACKEND_STATS_PORT` by default (`BACKEND_STATS_HOST` overrides with a comma-separated list) and every route requires the admin bearer token from `<IROH_DATA_DIR>/admin.token` or `BACKEND_ADMIN_TOKEN` (`specs/operator-auth.md`).

## Architecture

The backend is organized into specialized modules, each with clear responsibilities:

### Core Modules

| Module                 | Purpose                                                                  | Location                        |
| ---------------------- | ------------------------------------------------------------------------ | ------------------------------- |
| **`sync`**             | Read-only mirror sync lifecycle (progress tracking, task management)     | `src/sync/`                     |
| **`fs`**               | Filesystem watching and operations                                       | `src/fs/`                       |
| **`reconciler`**       | Sort-merge reconciliation engine (diff + apply planning)                 | `src/reconciler.rs`             |
| **`mirror_state`**     | SQLite persistence for mirror entries, conflicts, local configs, authors | `src/store/mirror_state/`       |
| **`auth`**             | Endpoint authentication hooks and in-memory whitelist                    | `src/protocol/auth.rs`          |
| **`event_store`**      | Append-only domain event log and snapshots                               | `src/store/event_store.rs`      |
| **`projection_cache`** | Event-sourced ticket and peer access read models                         | `src/store/projection_cache.rs` |
| **`ticket_policy`**    | Cedar Policy authorization engine for ticket/entitlement constraints     | `src/domain/ticket_policy.rs`   |
| **`ticket_store`**     | SQLite migration framework plus local joined-ticket records              | `src/store/ticket_store.rs`     |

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

1. **Issue** -> `generate_permit_policy()` produces Cedar text carried by the `TicketEvent::Issued` projection; `generate_entitlement_permit_policy()` produces per-entitlement Cedar text materialized from entitlement events
2. **Join** -> ticket-level `evaluate_join()` runs first; if an `entitlementId` is provided, `evaluate_entitlement_join()` runs second (both must pass)
3. **Revoke** -> ticket, entitlement, and peer access revocations append domain events; projections expose the current denied state
4. **Update constraints** -> `POST /api/tickets/constraints` appends a constraint update event and refreshes the projected ticket-level Cedar policy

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
  I -- no -> revoked/expired --> F
  I -- yes --> J{grantee_node_id bound?}
  J -- yes, different node --> F
  J -- yes, same node --> K[Evaluate entitlement Cedar policy]
  J -- no -> first claim --> K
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
  1. Scan local dir -> detect collisions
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
  - `mirror_entries` - tracked files + hashes
  - `sync_conflicts` - collision/error records
  - `read_mirror_configs` - subscribed shares + root paths
  - `space_authors` - per-space author identity mapping

- **Tickets and access state**: `SqliteTicketStore` in SQLite (`tickets.sqlite3`)
  - `events` - authoritative append-only ticket, peer, and sync domain events
  - `snapshots` - reducer snapshots for long event streams
  - `ticket_state_cache` - rebuilt projection for issued tickets, entitlements, consumer bindings, and constraints
  - `peer_state_cache` - rebuilt projection for peer trust, whitelist state, and active grants
  - `joined_tickets` - local records of shares joined via ticket
  - `schema_migrations` - applied migration tracking (created by `0000_init.sql`)
  - Migrations are auto-discovered from `src/sql/migrations/*.sql` (see [Ticket Policy](#ticket-policy-cedar))

Startup rebuilds trusted and whitelisted peers from `PeerEvent` projections. Ticket and peer access persistence lives in the event log, snapshots, projection caches, and `joined_tickets`.

Event emission defaults to `emit_strict()` / `emit_one_strict()` (`src/store/event_emitter.rs`), which append domain events atomically and propagate persistence or projection-refresh failures to callers. Non-critical telemetry and lifecycle observability paths may use `emit_best_effort()` / `emit_one_best_effort()`, which log failures via `tracing::warn!` without propagating them.

### Event stream compaction

Terminal-state event streams (revoked/expired tickets, fully-revoked peers, empty trust grants) are compacted periodically when the system is idle, or on demand via `POST /api/admin/compact`. Compaction deletes pre-snapshot events older than the retention window in one SQLite transaction and never touches post-snapshot events, so snapshots remain valid replay baselines. Active streams are snapshot-folded under the same window once they carry more than 200 old pre-snapshot events; the surviving snapshot plus the post-snapshot tail replays to the same state as the full log. Tuning (env vars):

- `EVENT_STREAM_RETENTION_DAYS` (default 90) — min age before events are eligible for deletion
- `COMPACTION_IDLE_THRESHOLD_SECS` (default 120) — seconds of silence before the system is idle
- `COMPACTION_INTERVAL_DAYS` (default 30) — min days between automatic compactions
- `COMPACTION_EVENT_THRESHOLD` (default 5000) — new events since the last compaction that force an early run

## Key Algorithms

### Sort-Merge Reconciliation

**Purpose**: Detect renames, create a plan of operations (Create/Update/Delete/Rename).

**File**: `src/reconciler.rs`

**Features**:

- O(1) per-step memory (streaming cursor, no materialization)
- Detects file renames via delete->create detection with buffering
- Configurable rename detection threshold
- Fault-tolerant: emits reconciliation conflicts without stopping

**Usage**:

```rust
use kinhive_backend::reconciler::{plan_reconciliation_from_cursor_with_config, ReconcilerConfig};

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

**Pattern**: Async fetch all bytes -> single `spawn_blocking` for all FS ops -> async DB updates.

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

Tests are split into tiers so the inner-loop stays fast. Use the `pnpm` aliases:

| Tier        | Command                     | What runs                                                            | Time    |
| ----------- | --------------------------- | -------------------------------------------------------------------- | ------- |
| Unit (fast) | `pnpm test:backend:fast`    | `cargo nextest run --lib` — pure logic in `src/` (~95 tests)         | ~1s     |
| Integration | `pnpm test:backend:integ`   | `cargo nextest run --tests` — every binary in `tests/` (Iroh-backed) | ~60-90s |
| Related     | `pnpm test:backend:related` | Unit + auto-selected integration tests based on changed file         | varies  |
| All         | `pnpm test:backend`         | Library + every integration binary                                   | ~60-90s |

### Unit tests (`pnpm test:backend:fast`)

Pure logic in `packages/backend/src/`: reducers, the reconciler, auth hooks, config, ticket policy, watcher coalescing, mirror-state persistence, validation. No Iroh, no QUIC, no temp dirs that need cleanup. Designed for sub-second feedback during development.

### Integration tests (`pnpm test:backend:integ`)

Each file under `packages/backend/tests/` builds as its own binary and exercises the full HTTP API surface. Most binaries spin up real Iroh endpoints (loopback, relay disabled) — see `tests/common/support.rs::TestNode`. Slowest binaries are `e2e_sync`, `e2e_backend_multi_app`, `api_grants`, and `api_authorization`.

Run a single binary directly when iterating:

```bash
cargo nextest run --manifest-path packages/backend/Cargo.toml --test api_shares
```

Auto-select relevant tests from a changed file:

```bash
# Source changes → unit tests + mapped integration binaries
pnpm test:backend:related packages/backend/src/reconciler/engine.rs

# Test file changes → unit tests + that specific binary
pnpm test:backend:related packages/backend/tests/api_shares.rs
```

Memory-budget tests are `#[ignore]`-d and Linux-only; run them via:

```bash
cargo test --manifest-path packages/backend/Cargo.toml -- --ignored memory_budget
```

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
├── app_state.rs                 # Shared AppState and shutdown handles
├── routes.rs                    # HTTP route table and OpenAPI document
├── startup.rs                   # Node identity, endpoint and app factory
├── lib.rs                       # Module composition and public re-exports
├── sync/
│   ├── mod.rs                   # Module definition + architecture docs
│   └── progress.rs              # SyncProgress, ReadSyncManager, ProgressThrottle
├── fs/
│   ├── mod.rs                   # Filesystem operations module
│   ├── scan.rs                  # Baseline full_scan and cached incremental_scan
│   └── watcher.rs               # WatcherManager and document write helpers
├── reconciler.rs                # Sort-merge reconciliation engine
├── protocol/
│   ├── auth.rs                  # Endpoint auth hooks
│   └── blob_auth.rs             # Blob-level authorization gate
├── store/
│   ├── event_store.rs           # Append-only domain events and snapshots
│   ├── projection_cache.rs      # Ticket and peer access read models
│   ├── ticket_store.rs          # Migrations and joined-ticket records
│   └── mirror_state/
│       ├── mod.rs               # Store, cursor and queries
│       └── migrations.rs        # Schema creation and old-schema upgrades

packages/backend/tests/
├── api.rs                       # HTTP endpoint tests (17 tests)
├── auth_hook.rs                 # Auth system tests (5 tests)
└── mirror_reconciliation.rs    # Reconciliation logic tests (7 tests)

spdd/analysis/                    # Research and postponed analysis
```

## Contributing

When adding new features:

1. **Write tests first** — unit + integration
2. **Update module READMEs** — document your changes
3. **Follow traits** — use dependency injection for filesystem ops (future)
4. **Check constraints** — memory, latency, error recovery
5. **Document architecture decisions** — why, not just what

Questions? See the code comments and inline documentation in each module.
