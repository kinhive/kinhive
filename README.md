# Kinhive

**Secure peer-to-peer file synchronization over Iroh.**

Kinhive is a monorepo combining a high-performance Rust backend with an interactive web frontend for sharing and synchronizing files privately over P2P networks.

## Quick Start

### Prerequisites

- Node.js 18+ (for web)
- Rust 1.70+ (for backend)
- pnpm (package manager)

### Run locally

```bash
# Install all dependencies
pnpm install

# Start full dev stack (backend + web)
pnpm dev:all

# Or run separately
pnpm dev:backend      # Rust backend on :46815
pnpm dev:web          # Web frontend on :3000
```

### Run tests

```bash
# End-to-end tests (Playwright)
# Automatically starts servers on isolated ports
pnpm test:e2e

# Backend unit tests
cd packages/backend && cargo test

# Build everything
pnpm build
```

### Multi-peer testing with Docker Compose

To test peer-to-peer synchronization between two isolated peers:

```bash
# Start two peers with separate backends and web UIs
docker compose up --build

# Access UIs:
#   Peer 1: http://localhost:3000
#   Peer 2: http://localhost:3002

# Stop all services
docker compose down -v
```

If you run this from inside the devcontainer, `LOCAL_WORKSPACE_FOLDER` is injected automatically so the bind mounts resolve against the host workspace instead of the container path.

## Project Structure

```
kinhive/
├── packages/
│   ├── backend/              # Rust P2P backend (Iroh + axum)
│   │   ├── src/
│   │   │   ├── sync/         # Read-only mirror sync lifecycle
│   │   │   ├── fs/           # Filesystem watching & operations
│   │   │   ├── reconciler.rs # Sort-merge diff engine
│   │   │   └── ...
│   │   ├── tests/            # Integration tests (17 tests)
│   │   ├── Cargo.toml        # Backend dependencies
│   │   └── README.md         # ↳ In-depth backend documentation
│   │
│   └── web/                  # Frontend (Ripple + Express proxy)
│       ├── src/
│       │   ├── client/       # Ripple UI components
│       │   └── server.mts    # Express server + tRPC proxy
│       ├── package.json
│       └── public/           # Built assets
│
├── docs/                     # Architecture documents
├── requirements/             # Backlog user stories (SPDD-compliant)
├── spdd/                     # SPDD artifacts (analysis, prompts, reviews)
├── test_search_ui.spec.ts    # E2E tests (Playwright)
├── pnpm-workspace.yaml       # Monorepo workspace config
└── README.md                 # ↳ This file
```

Pattern reference for contributors: [.github/patterns-inventory.md](.github/patterns-inventory.md).

## Key Features

### Write-owned shares (Publisher)

- **Create** a share mapping a local directory
- **WatcherManager** automatically detects file changes every 2 seconds
- Changes push to Iroh P2P network for subscribers to receive
- Progress visible to subscribers in real-time

### Read-only subscriptions (Subscriber)

- **Join** a share via ticket-based invite
- **Specify local root_path** where files should download
- **ReadSyncManager** background task continuously syncs files
- Progress tracked with phases: discovering → fetching → applying → completed

### Robust synchronization

- **Sort-merge reconciliation**: Detects renames, avoids duplicates, O(1) memory
- **Fault-tolerant**: Per-file errors recorded as conflicts; sync continues
- **Collision detection**: Warns when local files conflict with incoming
- **Resumable**: Sync config persisted; survives restarts

## System Architecture

### Two-sided sync model

```
┌─────────────────────────────┐        ┌──────────────────────────┐
│   OWNER (Write-capable)     │        │  SUBSCRIBER (Read-only)  │
│                             │        │                          │
│ 1. Create share             │        │  1. Join share           │
│    └→ Specify root path     │        │     └→ Provide root path │
│                             │        │                          │
│ 2. User edits files locally │        │  2. ReadSyncManager      │
│    (e.g., create file.txt)  │        │     Background loop:     │
│                             │        │     - Scan local dir     │
│ 3. WatcherManager (2s poll) │        │     - Fetch manifest     │
│    Detects changes          │        │     - Plan operations    │
│    Syncs to Iroh doc        │ ─────→ │     - Apply to disk      │
│    (file: + meta: keys)     │        │     - Report progress    │
│                             │        │     (every 3s, then      │
│                             │        │      throttle updates)   │
└─────────────────────────────┘        └──────────────────────────┘
```

### Backend modules

| Module             | Purpose                                           | Location              |
| ------------------ | ------------------------------------------------- | --------------------- |
| **`sync`**         | Read-only mirror sync logistics (tasks, progress) | `src/sync/`           |
| **`fs`**           | Filesystem watching for write-owned sharers       | `src/fs/`             |
| **`reconciler`**   | Sort-merge diff algorithm                         | `src/reconciler.rs`   |
| **`mirror_state`** | SQLite persistence (entries, conflicts, configs)  | `src/mirror_state.rs` |

**→ See [packages/backend/README.md](packages/backend/README.md) for in-depth backend documentation.**

## HTTP API

All endpoints served on `BACKEND_STATS_PORT` (default: 46815):

### Share management

- `POST /api/shares` — Create new share
- `GET /api/shares` — List shares
- `POST /api/shares/:shareId/join` — Join (subscribe) to a share
- `GET /api/shareSyncProgress?shareId=<id>` — Poll read-only sync progress
- `POST /api/shares/:shareId/write` — Write file to shared doc

### Node info

- `GET /api/node-info` — Node identity + peer count
- `GET /api/trusted-peers` — Whitelisted peer endpoints

## Environment Variables

### Backend

```bash
BACKEND_STATS_PORT=46815         # HTTP port for API endpoints
IROH_DATA_DIR=.data/iroh         # Where Iroh persists node state
```

### Web

```bash
WEB_PORT=3000                    # Frontend dev server port
BACKEND_STATS_PORT=46815         # Where to find backend API
```

### Testing

```bash
WEB_PORT=3001                    # Test runner uses isolated port
BACKEND_STATS_PORT=46816         # Test backend on separate port
IROH_DATA_DIR=.data/iroh-test    # Isolated test data
```

## Development Workflow

### Build & run locally

```bash
# Full stack
pnpm dev:all

# Backend only (watches for changes)
pnpm dev:backend

# Web only
pnpm dev:web

# Run multiple local peers
pnpm dev:peer1 &
pnpm dev:peer2
# → Different ports & Iroh data dirs
```

### Testing

```bash
# End-to-end (Playwright) — auto-starts test servers
pnpm test:e2e

# Backend unit + integration
cd packages/backend && cargo test

# Format & lint
pnpm format && pnpm lint
cargo fmt --manifest-path packages/backend/Cargo.toml
cargo clippy --manifest-path packages/backend/Cargo.toml
```

### Resilient Test Hook Workflow

For resilient local validation after larger edits, use a non-blocking Git hook
that runs quick checks first and then full backend tests.

Recommended hook policy:

- `pre-commit`: run fast checks only (`cargo test -p backend-rs --lib`, formatting/lint)

Which tiers to run for pre-push, PR, or CI is left to individual or team preference.

### Suggested Test Tiers

Split backend checks into tiers so expensive network tests are not run on every
small change:

- `Tier 0 (very fast)`: pure unit tests under `packages/backend/src/**` (no real FS/network)
- `Tier 1 (fast)`: integration API tests with in-process HTTP app (`packages/backend/tests/api.rs`)
- `Tier 2 (medium)`: real filesystem behavior tests (`packages/backend/tests/mirror_reconciliation.rs` and focused fs tests)
- `Tier 3 (slowest)`: full two-node Iroh connectivity and sync flow (`packages/backend/tests/e2e_sync.rs`)

Tier choice for pre-push or CI (Tier 1, 2, or 3) is not mandated here.

### Code organization conventions

- **Backend tests**: `packages/backend/tests/*.rs` (integration) + `src/*.rs` (unit)
- **Module documentation**: `src/*/README.md` explains design, types, integration points
- **API types**: `src/lib.rs` near HTTP handlers
- **Database schema**: Comment annotations in `mirror_state.rs`

## Important Concepts

### Iroh

Third-party P2P library providing:

- **Docs**: Collaborative key-value stores synced over P2P
- **Blobs**: Content-addressed blob storage
- **Endpoint**: QUIC-based connections between peers

Files are stored as Iroh docs with:

- `file:<path>` — File content (binary)
- `meta:file:<path>` — Metadata (JSON: size, mtime)

### Shares & Capabilities

Every share has a capability:

- **Write** (owner): Create share, watch local files, sync changes upstream
- **Read** (subscriber): Download files, see progress, no uploads

Enforced via capability check + HTTP validation.

### Reconciliation

When a subscriber syncs:

1. **Planning** (sort-merge): Compare local mirror state with incoming manifest
   - Detects: Creates, Updates, Deletes, Renames
   - Handles: Collisions, missing local files
   - Output: Vec of `ReconciliationAction`

2. **Applying** (atomic batch): Execute all FS ops in single `spawn_blocking` call
   - All `std::fs::*` calls together (no thread thrashing)
   - Per-file errors recorded as conflicts (fault-tolerant)
   - DB updates afterwards (async)

### Sync phases (subscriber)

| Phase                     | What happens                              | Typical duration |
| ------------------------- | ----------------------------------------- | ---------------- |
| `discovering-local-state` | Scan local dir to find pre-existing files | <1s              |
| `fetching-manifest`       | Download file list from owner via P2P     | 100ms–10s        |
| `applying-plan`           | Download files + write to disk            | 100ms–30s+       |
| `completed`               | ✅ Sync succeeded                         | (final)          |
| `error`                   | ❌ Fatal error; will retry next interval  | (final)          |

Progress reported every ~750ms; can be polled from UI.

## Testing & Quality

### Test coverage

- **29 backend unit tests** — Reconciliation, auth, persistence
- **17 API integration tests** — HTTP workflows, end-to-end sync
- **E2E Playwright tests** — User-visible flows

### Fault tolerance

- Per-file errors (e.g., write fails) → recorded as conflict, sync continues
- Transient P2P timeouts → automatic retry (up to 50 attempts over 100s)
- Subscriber can pause/restart share join — config persisted in SQLite

### Performance constraints

- **Memory**: O(1) reconciliation (streaming), configurable cursor batch size (default 2048)
- **Latency**: 2s polling (filesystem) + 3s sync loop (P2P)
- **Throughput**: 1000+ files supported; tested with moderate file trees

## Known Limitations & Future Work

### Current limitations

- Filesystem polling (2s latency) — planned replacement with `notify` crate (OS events)
- No selective file syncing (all-or-nothing per share)
- No compression for large file transfers

### Planned improvements

See [requirements/](requirements/) and [spdd/analysis/](spdd/analysis/) directories for the full backlog.

Highlights:

1. **Memory budget guards** — CI regression detection for sync paths
2. **Watcher-origin tracking** — Eliminate redundant downloads in bidirectional sync
3. **UI flow redesign** — Consumer-friendly sharing UX (phases 2 and 3)
4. **Event sourcing adoption** — Audit trail and undo capability

## Contributing

**Code style**: See `.github/copilot-instructions.md` for conventions.

**When modifying**:

- Update tests + module READMEs
- Run `pnpm build && cargo test`
- Check that E2E tests pass: `pnpm test:e2e`

## Resources

- **Backend README**: [packages/backend/README.md](packages/backend/README.md)
- **Sync module**: [packages/backend/src/sync/README.md](packages/backend/src/sync/README.md)
- **FS module**: [packages/backend/src/fs/README.md](packages/backend/src/fs/README.md)
- **Architecture**: [docs/](docs/)
- **Roadmap**: [requirements/](requirements/) and [spdd/analysis/](spdd/analysis/)
- **Iroh docs**: https://iroh.computer/
- **Ripple framework**: https://ripple-lang.dev/

## Docs Index

- **Contributor instructions**: [.github/copilot-instructions.md](.github/copilot-instructions.md)
- **Patterns inventory**: [.github/patterns-inventory.md](.github/patterns-inventory.md)
- **Project structure and guidelines**: [docs/05-project-structure-and-guidelines.md](docs/05-project-structure-and-guidelines.md)
- **OpenAPI frontend discovery**: [docs/06-openapi-frontend-discovery.md](docs/06-openapi-frontend-discovery.md)
- **Security model**: [spdd/analysis/03-connection-security-design.md](spdd/analysis/03-connection-security-design.md)

## License

[To be determined]

## Notes

- Share creation, ticket generation, and ticket join are implemented through the Rust backend API.
- `shareJoin` auto-whitelists ticket node IDs; `nodeInfo` exposes `whitelistedPeers`.
- Multi-peer local harness scripts are available (`dev:peer1`, `dev:peer2`).

## Control Plane vs Data Plane

- The HTTP API is intended as a control plane for the owner-facing frontend UI (create/list shares, generate/join tickets, node diagnostics).
- Peer-to-peer data synchronization and capability-bearing replication are handled by Iroh protocols (`iroh-docs`, `iroh-blobs`, `iroh-gossip`) over QUIC.
- Deployments may expose the HTTP API via reverse proxy if desired. When doing so, treat it as an admin/control endpoint and apply normal edge protections (TLS termination, authn/authz, rate limiting, network policy).

## Adding New Packages

1. Create `packages/<name>` directory.
2. Add a `package.json` with scripts (`build`, `dev`, `lint`).
3. Add `tsconfig.json` extending `../../tsconfig.base.json`.
4. Update any shared README docs if needed.

## Linting & Formatting

Prettier and ESLint are configured at the root. Run:

```sh
pnpm lint        # ESLint
pnpm format:check # Prettier (check only)
pnpm format      # Prettier (auto-fix)
pnpm lint:fix    # ESLint auto-fix
```

## Tailwind CSS Setup (Web)

- Tailwind v4 is configured via Vite’s `css.postcss` with `@tailwindcss/postcss` and `autoprefixer` in `packages/web/vite.config.mts`.
- Tailwind styles are loaded from `packages/web/src/client/tailwind.css` using `@tailwind base; @tailwind components; @tailwind utilities;`.
- Content scanning includes `.ripple` files via `packages/web/tailwind.config.ts`.

No standalone `postcss.config.*` is needed.

## License

Private / Internal – no explicit license.
