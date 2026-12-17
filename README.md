# Kinhive

[![CI](https://github.com/kinhive/kinhive/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/kinhive/kinhive/actions/workflows/ci.yml) [![CodeQL](https://github.com/kinhive/kinhive/actions/workflows/codeql.yml/badge.svg?branch=main)](https://github.com/kinhive/kinhive/actions/workflows/codeql.yml) [![License: AGPL-3.0-only](https://img.shields.io/badge/license-AGPL--3.0--only-blue.svg)](LICENSE) [![GHCR: public images](https://img.shields.io/badge/ghcr.io-public%20images-blue.svg?logo=docker)](https://github.com/orgs/kinhive/packages)

Secure peer-to-peer file synchronization over Iroh.

> Polish version / Wersja polska: [README.pl.md](README.pl.md)

Kinhive is a monorepo for sharing local folders as access-controlled peer-to-peer Spaces. It combines a Rust backend built on Iroh, axum, SQLite, and Cedar with a Ripple/TSRX web UI served through a small Node HTTP proxy.

## Current Capabilities

- Create a Space from a local folder and publish file changes through Iroh docs/blobs.
- Invite another peer with a user-facing Space Invite string (`kinhive1_...`) created by `POST /api/invites/create`.
- Redeem invites with `POST /api/invites/redeem` and sync the Space into a local root path.
- Run bidirectional sync for Write-capable Spaces and read-sync for Read-capable Spaces.
- Download content from multiple providers concurrently (`GET /api/contentProviders`, `MAX_CONCURRENT_DOWNLOADS`).
- Track sync progress, filesystem conflicts, activity, issued/joined tickets, entitlements, and peer grants.
- Resolve filesystem conflicts through the UI or `POST /api/conflicts/resolve` and `POST /api/conflicts/resolve-all`.
- Enforce ticket and entitlement constraints with Cedar policies and event-sourced projections.
- Manage per-space directional trust grants and discoverable peers (`/api/trust/*`).
- Authenticate every HTTP route with a per-node admin bearer token (`specs/operator-auth.md`).
- Compact the event stream periodically or on demand (`POST /api/admin/compact`).
- Prune expired pending invite links after a retention window (`POST /api/admin/prune-invites`, `INVITE_LINK_RETENTION_DAYS`).
- Optionally run strict peer whitelist checks with `IROH_PEER_WHITELIST=strict`.

## Quick Start

### Prerequisites

- Node.js 26 (`.nvmrc`)
- pnpm 12.16.1 (`packageManager` in `package.json`)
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

# Backend tests (cargo nextest)
pnpm test:backend          # full backend suite
pnpm test:backend:fast     # unit tests only
pnpm test:backend:integ    # integration tests only
pnpm test:backend:memory   # memory-budget tests (each in its own process)

# Frontend unit and integration tests
pnpm test:frontend:unit
pnpm test:frontend:integration

# Full frontend test chain, including Playwright
pnpm test:frontend

# Main local E2E workflow
pnpm test:e2e

# Playwright split by tag
pnpm test:e2e:quick        # everything except @docker-tagged specs
pnpm test:e2e:compose      # @docker specs against the compose stack

# Backend API E2E (Vitest)
pnpm test:e2e:backend

# CI-equivalent checks
pnpm test:ci

# Formatting and linting
pnpm format:check
pnpm lint
```

Generated OpenAPI artifacts are committed and checked by CI:

```bash
pnpm generate:openapi      # backend JSON + generated TypeScript types
pnpm generate:openapi:zod  # zod schemas derived from the generated OpenAPI
pnpm check:openapi:generated
```

Repository maintenance helpers:

```bash
pnpm check:spec-links      # verify links between specs, docs, and planning artifacts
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

For production-style deployments (reverse proxy, TLS, auth), see `docs/10-deployment.md`, `docker-compose.prod.yml`, and the Ansible playbooks under `infra/`.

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
│   │   │   ├── app_state.rs  # shared app state and shutdown handles
│   │   │   ├── routes.rs     # HTTP route table and OpenAPI document
│   │   │   ├── startup.rs    # node identity, endpoint, and app factory
│   │   │   └── lib.rs        # module composition and public re-exports
│   │   ├── tests/            # backend integration tests
│   │   └── README.md         # backend-specific documentation
│   └── web/                  # Ripple/TSRX frontend and Node proxy server
│       ├── e2e/              # Playwright UI smoke specs
│       ├── src/client/       # UI, hooks, REST client, generated OpenAPI types
│       └── src/server.mts    # static server and /api proxy
├── tests/e2e/                # Playwright and Vitest E2E specs and helpers
├── docs/                     # contributor and process documentation
├── specs/                    # living specifications for current behavior
├── spdd/                     # SPDD prompts, analysis, and review artifacts
├── infra/                    # Ansible deployment for self-hosted VPS hosts
├── scripts/                  # repo tooling: OpenAPI checks, spec links, hooks
├── docker-compose.yml        # two-peer local test stack
├── docker-compose.prod.yml   # production compose stack
└── playwright.config.ts      # root Playwright config (tests/e2e)
```

## Runtime Model

A Space is the core sharing unit. It is backed by an Iroh docs namespace, has a stable cryptographic identity, stores metadata in the document, and keeps the local filesystem root private in local SQLite state.

Write-capable Spaces run a filesystem watcher first, then read-sync after the initial watcher baseline completes. This prevents read-sync from re-downloading files that already exist locally. Read-only Spaces skip the watcher and run read-sync directly.

Sync uses Iroh docs for metadata and Iroh blobs for content. Per-file errors are recorded as conflicts so the sync loop can continue processing other files. Conflicts are exposed through `GET /api/shareConflicts?shareId=...` and shown in the web UI, where they can be resolved individually or in bulk. Content downloads can race several providers for the same blob.

Tickets and peer trust are event-sourced. Issued tickets, entitlements, peer grants, and revocations are appended as events and materialized into projection caches. Cedar policies evaluate ticket and entitlement constraints, including periodic expiry enforcement. The event stream is snapshotted periodically and compacted to bound storage growth.

## HTTP API

The backend serves REST endpoints on `BACKEND_STATS_PORT` (bound to dual-stack loopback `127.0.0.1` and `::1` by default) and exposes OpenAPI at `/api/openapi.json`. The web server proxies every `/api/*` request to the backend. Every route — including the OpenAPI document — requires the node's admin token as `Authorization: Bearer <token>` (`specs/operator-auth.md`); the token lives in `<IROH_DATA_DIR>/admin.token` (or `BACKEND_ADMIN_TOKEN`) and the web UI prompts for it.

Main endpoint groups:

| Area         | Endpoints                                                                                                                                                                                                                                                                                                                                                   |
| ------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| System       | `GET /api/openapi.json`, `GET /api/nodeInfo`, `GET /api/mounts`, `GET /api/contentProviders`, `GET /api/activity`                                                                                                                                                                                                                                           |
| Spaces       | `GET /api/sharesList`, `POST /api/shareCreate`, `POST /api/shareRemove`, `GET /api/shareSyncProgress`, `GET /api/shares/{id}/available`, `GET /api/shares/{id}/freed`, `POST /api/shareFreePath`, `POST /api/shareRestorePath`, `GET /api/shares/{id}/compat`, `GET /api/shares/{id}/selection`, `PUT /api/shares/{id}/selection`, `POST /api/validatePath` |
| Conflicts    | `GET /api/shareConflicts`, `POST /api/conflicts/resolve`, `POST /api/conflicts/resolve-all`                                                                                                                                                                                                                                                                 |
| Invites      | `POST /api/invites/create`, `GET /api/invites/list`, `POST /api/invites/redeem`                                                                                                                                                                                                                                                                             |
| Tickets      | `GET /api/tickets/issued`, `GET /api/tickets/joined`, `POST /api/tickets/revoke`, `POST /api/tickets/constraints`                                                                                                                                                                                                                                           |
| Entitlements | `GET /api/entitlements`, `POST /api/entitlements/revoke`                                                                                                                                                                                                                                                                                                    |
| Peers        | `GET /api/peers`, `POST /api/peers/label`, `POST /api/peers/grant`, `POST /api/peers/revoke`, `POST /api/peers/revokeShare`, `GET /api/sharePeers`                                                                                                                                                                                                          |
| Trust        | `GET /api/trust/grants`, `POST /api/trust/grant`, `DELETE /api/trust/grant`, `GET /api/trust/peers`, `GET /api/trust/discoverable`, `POST /api/trust/new-space-default`                                                                                                                                                                                     |
| Admin        | `POST /api/admin/compact`, `POST /api/admin/prune-invites`                                                                                                                                                                                                                                                                                                  |
| Diagnostics  | `GET /api/diagnostics/bundle`, `POST /api/diagnostics/client-event`                                                                                                                                                                                                                                                                                         |

## Environment Variables

### Backend

| Variable                               | Default                                         | Purpose                                                                  |
| -------------------------------------- | ----------------------------------------------- | ------------------------------------------------------------------------ |
| `BACKEND_STATS_PORT`                   | `46815`                                         | HTTP API port for `kinhive-backend`                                      |
| `BACKEND_STATS_HOST`                   | `127.0.0.1,::1`                                 | Comma-separated bind addresses for the HTTP API (`::` in containers)     |
| `BACKEND_ADMIN_TOKEN`                  | generated                                       | Admin bearer token override (default: `<IROH_DATA_DIR>/admin.token`)     |
| `IROH_DATA_DIR`                        | `.data/iroh`                                    | Backend state directory for Iroh and SQLite data                         |
| `IROH_BIND_PORT`                       | unset (ephemeral)                               | Pin the Iroh QUIC/UDP socket port (for static port forwards)             |
| `IROH_PEER_WHITELIST`                  | open mode                                       | Set to `strict` to reject non-whitelisted managed ALPN peers             |
| `RUST_LOG`                             | `kinhive_backend=info,warn` (`info` in compose) | Rust tracing filter                                                      |
| `HEALTH_PROBE_HOST`                    | `127.0.0.1`                                     | Target host probed by the `health-probe` binary                          |
| `SYNC_LOOP_INTERVAL_SECS`              | `3`                                             | Main sync loop interval                                                  |
| `SYNC_PROGRESS_THROTTLE_MS`            | `750`                                           | Minimum interval between progress updates                                |
| `AUTH_ENFORCEMENT_INTERVAL_SECS`       | `10`                                            | Periodic entitlement expiry enforcement interval                         |
| `SHARE_IMPORT_TIMEOUT_SECS`            | `10`                                            | Timeout for document import during invite redemption                     |
| `SHARE_MANIFEST_TIMEOUT_SECS`          | `2`                                             | Timeout per manifest fetch attempt                                       |
| `SHARE_MANIFEST_MAX_ATTEMPTS`          | `50`                                            | Maximum manifest fetch attempts                                          |
| `MAX_CONCURRENT_DOWNLOADS`             | `3`                                             | Max concurrent provider download attempts per blob                       |
| `PROVIDER_CONNECT_TIMEOUT_MS`          | `30000`                                         | Time allowed to connect to one blob provider before failing over         |
| `CONTENT_FETCH_TIMEOUT_SECS`           | `600`                                           | Upper bound on one blob fetch across all of its providers                |
| `APPLY_BATCH_BYTE_BUDGET_MIB`          | `256`                                           | Max MiB of staged content one apply batch holds                          |
| `PROVIDER_FAILURE_THRESHOLD`           | `3`                                             | Consecutive provider failures before the provider is parked              |
| `STORE_MAX_ACTIVITY_EVENTS`            | `200`                                           | In-memory activity event cap                                             |
| `STORE_SNAPSHOT_THRESHOLD`             | `100`                                           | Events before projection snapshot                                        |
| `MIRROR_CURSOR_BATCH_SIZE`             | `2048`                                          | Mirror cursor page size                                                  |
| `EVENT_STREAM_RETENTION_DAYS`          | `90`                                            | Min age before events become eligible for compaction                     |
| `COMPACTION_IDLE_THRESHOLD_SECS`       | `120`                                           | Seconds of silence before the node counts as idle for compaction         |
| `COMPACTION_INTERVAL_DAYS`             | `30`                                            | Min days between automatic compactions                                   |
| `COMPACTION_EVENT_THRESHOLD`           | `5000`                                          | New events since last compaction that force an early pass                |
| `INVITE_LINK_RETENTION_DAYS`           | `30`                                            | Days an expired pending invite link is kept before its history is pruned |
| `INVITE_RETENTION_SWEEP_INTERVAL_SECS` | `3600`                                          | Interval between expired invite-link prune passes                        |
| `DIAGNOSTICS_MAX_CLIENT_EVENTS`        | `100`                                           | Max client error reports kept for the diagnostics bundle                 |
| `BLOB_RECLAIM_STALL_INTERVALS`         | `15`                                            | Sweep intervals before a stalled staged reclamation is reported          |

Filesystem watcher tuning (`packages/backend/src/fs/watcher_config.rs`):

| Variable                               | Default  | Purpose                                                |
| -------------------------------------- | -------- | ------------------------------------------------------ |
| `WATCHER_DEBOUNCE_TIME_MS`             | `500`    | Debounce window absorbing editor burst-writes          |
| `WATCHER_DEBOUNCE_MAX_EVENTS`          | `100`    | Event count that triggers a flush during bulk copies   |
| `WATCHER_POLL_MIN_SECS`                | `10`     | Polling fallback lower bound                           |
| `WATCHER_POLL_MAX_SECS`                | `120`    | Polling fallback upper bound (idle backoff)            |
| `WATCHER_POLL_BACKOFF_FACTOR`          | `2`      | Exponential polling backoff factor                     |
| `WATCHER_CACHE_MAX_FILES_PER_DIR`      | `5000`   | Per-directory watcher index size cap                   |
| `WATCHER_CACHE_MAX_PATH_BYTES_PER_DIR` | `524288` | Per-directory path byte budget                         |
| `WATCHER_PHASE2_PARALLELISM`           | `8`      | Parallelism of the watcher's second phase (1–32)       |
| `WATCHER_LINUX_NICE_LEVEL`             | `10`     | Nice level for polling threads on Linux                |
| `WATCHER_FORCE_POLLING`                | `false`  | Skip notify and always use polling (tests/debugging)   |
| `WATCHER_INITIAL_SCAN_TIMEOUT_SECS`    | `60`     | Bounds read-sync gating during startup and write joins |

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
- `docs/05-project-structure-and-guidelines.md` - repository structure, working conventions, goals and non-goals.
- `docs/06-openapi-frontend-discovery.md` - OpenAPI generation and discovery.
- `docs/07-testing-strategy.md` - current test tiers, ports, and compose workflow.
- `docs/09-ci-performance-analysis.md` - CI and local build performance analysis.
- `docs/10-deployment.md` - production deployment on small self-hosted VPS hosts.
- `docs/11-synology-deployment.md` - running a node on a Synology NAS with a read-only source folder.
- `docs/12-joiner-quickstart.md` - joiner quickstart: install, join a Space, verify and measure the sync.
- `docs/13-logging-and-diagnostics.md` - logging, diagnostics and support escalation.
- `docs/e2e-sync-flow-diagram.md` - traced owner-to-joiner sync flow over a Space Invite.
- `specs/` - living specifications for Space identity, sync, authorization, tickets, watcher behavior, UI, personas, web infrastructure and deployment security, plus the conformance audit.
- [GitHub issues](https://github.com/kinhive/kinhive/issues) - story cards (`type:story`) and the Projects board that mirrors them.
- `spdd/` - SPDD process artifacts, prompts, reviews, and analysis.
- `README.pl.md` - Polish translation of this document.
- `CONTRIBUTING.md` - development setup, SPDD workflow, CLA signing and pull request expectations.

## License

kinhive is licensed under the **GNU Affero General Public License v3.0 only** (`AGPL-3.0-only`); the full text is in [LICENSE](LICENSE).

Copyright (C) 2026 baterja and kinhive contributors.

The AGPL network clause applies here: anyone who runs a modified kinhive as a network service must offer the corresponding source to its users.

`packages/protocol` (`kinhive-protocol`) is licensed under **MIT OR Apache-2.0**; the full texts are in [packages/protocol/LICENSE-MIT](packages/protocol/LICENSE-MIT) and [packages/protocol/LICENSE-APACHE](packages/protocol/LICENSE-APACHE).

Contributions to the Project are accepted under the [Contributor License Agreement](CLA.md): You keep copyright in Your Contributions, and the Project may relicense them only under another OSI-approved open source license. By opening a pull request you agree to its terms.
