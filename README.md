# Kinhive

Secure peer-to-peer file synchronization over Iroh.

Kinhive is a monorepo for sharing local folders as access-controlled peer-to-peer Spaces. It combines a Rust backend built on Iroh, axum, SQLite, and Cedar with a Ripple/TSRX web UI served through a small Node HTTP proxy.

> Naming note: the repository directory is still `kinhive`, while package, Docker, and UI artifacts mostly use `kinhive`. Story 35 tracks the pending project-wide naming cleanup.

## Current Capabilities

- Create a Space from a local folder and publish file changes through Iroh docs/blobs.
- Invite another peer with a user-facing Space Invite string (`shinv1_...`) created by `POST /api/invites/create`.
- Redeem invites with `POST /api/invites/redeem` and sync the Space into a local root path.
- Run bidirectional sync for Write-capable Spaces and read-sync for Read-capable Spaces.
- Track sync progress, filesystem conflicts, activity, issued/joined tickets, entitlements, and peer grants.
- Enforce ticket and entitlement constraints with Cedar policies and event-sourced projections.
- Optionally run strict peer whitelist checks with `IROH_PEER_WHITELIST=strict`.

## Quick Start

### Prerequisites

- Node.js 24 (`.nvmrc`)
- pnpm 10.33.0 (`packageManager` in `package.json`)
- Rust stable (`rust-toolchain.toml`)
- Docker, only for compose-based multi-peer testing

### Install and run

```bash
pnpm install
pnpm dev:all
```

By default this starts:

- backend API on `http://localhost:46815`
- web UI on `http://localhost:3000`

Run each side independently when needed:

```bash
pnpm dev:backend
pnpm dev:web
```

For two local peers without Docker:

```bash
pnpm dev:peer1
pnpm dev:peer2
```

`dev:peer1` uses web port `3000`, backend port `46815`, and `.data/iroh-peer1`. `dev:peer2` uses web port `3002`, backend port `46817`, and `.data/iroh-peer2`.

## Development Commands

```bash
# Build web and backend
pnpm build

# Build only one side
pnpm build:web
pnpm build:backend

# Backend tests
pnpm test:backend

# Frontend unit and integration tests
pnpm test:frontend:unit
pnpm test:frontend:integration

# Full frontend test chain, including Playwright
pnpm test:frontend

# Main local E2E workflow
pnpm test:e2e

# CI-equivalent checks
pnpm test:ci

# Formatting and linting
pnpm format:check
pnpm lint
```

Generated OpenAPI artifacts are committed and checked by CI:

```bash
pnpm generate:openapi
pnpm check:openapi:generated
```

## Docker Compose Multi-Peer Test

The compose stack runs two isolated peers on a bridge network with separate backend and web containers.

```bash
docker compose up --build --wait -d
pnpm test:e2e:compose
docker compose down -v
```

Default compose ports intentionally avoid the normal dev ports:

| Service        | Container port | Host port |
| -------------- | -------------- | --------- |
| peer-1 web     | 3000           | 13000     |
| peer-2 web     | 3002           | 13002     |
| peer-1 backend | 46815          | 13815     |
| peer-2 backend | 46817          | 13817     |

Override with `PEER1_WEB_PORT`, `PEER2_WEB_PORT`, `PEER1_BACKEND_PORT`, and `PEER2_BACKEND_PORT`. See `compose-e2e.env` and `docs/07-testing-strategy.md` for host/devcontainer details.

## Repository Layout

```text
.
├── packages/
│   ├── backend/              # Rust backend: Iroh, axum, SQLite, Cedar
│   │   ├── src/
│   │   │   ├── domain/       # events, reducers, policies, space invites
│   │   │   ├── fs/           # filesystem watchers and path validation
│   │   │   ├── handlers/     # HTTP handlers grouped by API area
│   │   │   ├── protocol/     # entitlement claim ALPN protocol
│   │   │   ├── services/     # peer and sync orchestration services
│   │   │   ├── store/        # SQLite stores and projection caches
│   │   │   ├── sync/         # read-sync lifecycle and progress
│   │   │   └── lib.rs        # app composition and route registration
│   │   ├── tests/            # backend integration and E2E tests
│   │   └── README.md         # backend-specific documentation
│   └── web/                  # Ripple/TSRX frontend and Node proxy server
│       ├── src/client/       # UI, hooks, REST client, generated OpenAPI types
│       └── src/server.mts    # static server and /api proxy
├── docs/                     # contributor and process documentation
├── specs/                    # living specifications for current behavior
├── requirements/             # SPDD user-story backlog and dashboard
├── spdd/                     # SPDD prompts, analysis, and review artifacts
├── tests/                    # Node/Vitest E2E support
└── test_search_ui*.spec.ts   # Playwright browser E2E specs
```

## Runtime Model

A Space is the core sharing unit. It is backed by an Iroh docs namespace, has a stable cryptographic identity, stores metadata in the document, and keeps the local filesystem root private in local SQLite state.

Write-capable Spaces run a filesystem watcher first, then read-sync after the initial watcher baseline completes. This prevents read-sync from re-downloading files that already exist locally. Read-only Spaces skip the watcher and run read-sync directly.

Sync uses Iroh docs for metadata and Iroh blobs for content. Per-file errors are recorded as conflicts so the sync loop can continue processing other files. Conflicts are exposed through `GET /api/shareConflicts?shareId=...` and shown in the web UI.

Tickets and peer trust are event-sourced. Issued tickets, entitlements, peer grants, and revocations are appended as events and materialized into projection caches. Cedar policies evaluate ticket and entitlement constraints, including periodic expiry enforcement.

## HTTP API

The backend serves REST endpoints on `BACKEND_STATS_PORT` (bound to `127.0.0.1` by
default) and exposes OpenAPI at `/api/openapi.json`. The web server proxies every `/api/*`
request to the backend. Every route — including the OpenAPI document — requires the node's
admin token as `Authorization: Bearer <token>` (`specs/operator-auth.md`); the token lives
in `<IROH_DATA_DIR>/admin.token` (or `BACKEND_ADMIN_TOKEN`) and the web UI prompts for it.

Main endpoint groups:

| Area         | Endpoints                                                                                                                                                  |
| ------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------- |
| System       | `GET /api/openapi.json`, `GET /api/nodeInfo`, `GET /api/mounts`, `GET /api/activity`                                                                       |
| Spaces       | `GET /api/sharesList`, `POST /api/shareCreate`, `POST /api/shareRemove`, `GET /api/shareSyncProgress`, `GET /api/shareConflicts`, `POST /api/validatePath` |
| Invites      | `POST /api/invites/create`, `GET /api/invites/list`, `POST /api/invites/redeem`                                                                            |
| Tickets      | `GET /api/tickets/issued`, `GET /api/tickets/joined`, `POST /api/tickets/revoke`, `POST /api/tickets/constraints`                                          |
| Entitlements | `GET /api/entitlements`, `POST /api/entitlements/revoke`                                                                                                   |
| Peers        | `GET /api/peers`, `POST /api/peers/grant`, `POST /api/peers/revoke`, `POST /api/peers/revokeShare`, `GET /api/sharePeers`                                  |

Legacy share-ticket and share-join routes are kept only for targeted tests via `with_legacy_share_routes`; the public invite flow uses `/api/invites/*`.

## Environment Variables

### Backend

| Variable                         | Default           | Purpose                                                               |
| -------------------------------- | ----------------- | --------------------------------------------------------------------- |
| `BACKEND_STATS_PORT`             | `46815`           | HTTP API port for `backend-rs`                                        |
| `BACKEND_STATS_HOST`             | `127.0.0.1`       | Interface the HTTP API binds to (set `0.0.0.0` in container networks) |
| `BACKEND_ADMIN_TOKEN`            | generated         | Admin bearer token override (default: `<IROH_DATA_DIR>/admin.token`)  |
| `IROH_DATA_DIR`                  | `.data/iroh`      | Backend state directory for Iroh and SQLite data                      |
| `IROH_BIND_PORT`                 | unset (ephemeral) | Pin the Iroh QUIC/UDP socket port (for static port forwards)          |
| `IROH_PEER_WHITELIST`            | open mode         | Set to `strict` to reject non-whitelisted managed ALPN peers          |
| `RUST_LOG`                       | `info` in compose | Rust tracing filter                                                   |
| `SYNC_LOOP_INTERVAL_SECS`        | `3`               | Main sync loop interval                                               |
| `SYNC_PROGRESS_THROTTLE_MS`      | `750`             | Minimum interval between progress updates                             |
| `AUTH_ENFORCEMENT_INTERVAL_SECS` | `10`              | Periodic entitlement expiry enforcement interval                      |
| `SHARE_IMPORT_TIMEOUT_SECS`      | `10`              | Timeout for document import during invite redemption                  |
| `SHARE_MANIFEST_TIMEOUT_SECS`    | `2`               | Timeout per manifest fetch attempt                                    |
| `SHARE_MANIFEST_MAX_ATTEMPTS`    | `50`              | Maximum manifest fetch attempts                                       |
| `STORE_MAX_ACTIVITY_EVENTS`      | `200`             | In-memory activity event cap                                          |
| `STORE_SNAPSHOT_THRESHOLD`       | `100`             | Events before projection snapshot                                     |
| `MIRROR_CURSOR_BATCH_SIZE`       | `2048`            | Mirror cursor page size                                               |

### Web

| Variable             | Default in scripts | Purpose                                                                                      |
| -------------------- | ------------------ | -------------------------------------------------------------------------------------------- |
| `WEB_PORT`           | `3000`             | Web server port                                                                              |
| `WEB_HOST`           | `127.0.0.1`        | Bind address for the web server (unset = loopback, empty = all interfaces)                   |
| `BACKEND_STATS_HOST` | `localhost`        | Host the `/api` proxy forwards to                                                            |
| `BACKEND_STATS_PORT` | `46815`            | Backend API port used by the proxy                                                           |
| `NODE_ENV`           | unset              | Uses `.env.test` when set to `test`, otherwise `.env.local` if `WEB_PORT` is not already set |

## Documentation Map

- `packages/backend/README.md` - backend module and API details.
- `docs/07-testing-strategy.md` - current test tiers, ports, and compose workflow.
- `docs/06-openapi-frontend-discovery.md` - OpenAPI generation and discovery.
- `specs/` - living specifications for Space identity, sync, authorization, tickets, watcher behavior, UI, and web infrastructure.
- `requirements/README.md` - generated backlog dashboard.
- `spdd/` - SPDD process artifacts, prompts, reviews, and analysis.
