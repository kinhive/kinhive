# Iroh Rewrite Worklog

Status: **Migration complete** — Rust backend is now the active backend path and Node backend has been removed.

## Current Backend

### `packages/backend`

Rust backend (`axum` + Iroh stack) is the production development path.

| File             | Purpose                                                             |
| ---------------- | ------------------------------------------------------------------- |
| `src/lib.rs`     | App wiring (`create_app`, handlers, startup/shutdown orchestration) |
| `src/main.rs`    | Thin entrypoint calling `backend_rs::run()`                         |
| `src/watcher.rs` | `WatcherManager` filesystem poller + doc/blob sync                  |
| `src/auth.rs`    | `AuthHook` (`EndpointHooks`) whitelist enforcement                  |

### Dependency set (known-good)

```toml
iroh         = "0.96.1"
iroh-blobs   = "0.98.0"
iroh-docs    = "0.96.0"
iroh-gossip  = "0.96.0"
```

## API Endpoints

| Method | Path               | Description                                                     |
| ------ | ------------------ | --------------------------------------------------------------- |
| `GET`  | `/api/nodeInfo`    | Node ID, addresses, active watchers, `whitelistedPeers`         |
| `GET`  | `/api/sharesList`  | List document namespaces and metadata                           |
| `POST` | `/api/shareCreate` | Create share doc, write metadata, optional watcher              |
| `POST` | `/api/shareTicket` | Generate `DocTicket` string                                     |
| `POST` | `/api/shareJoin`   | Import ticket, auto-whitelist ticket node IDs, optional watcher |

## Auth / Whitelist

- `AuthHook` wraps an `Arc<RwLock<HashSet<EndpointId>>>` whitelist.
- Unknown peers are **always rejected** on managed ALPNs — there is no open mode.
- Whitelist additions happen through the ticket join flow (`shareJoin`) by consuming `ticket.nodes`.

## Sync Model

- Poll-based watcher (`walkdir`, 2-second interval) tracks local file changes.
- Changed/new files: `doc.set_bytes("file:<rel>", content)` plus metadata key.
- Deleted files: `doc.del(...)` for both content and metadata keys.
- `stop_all()` cleanly aborts all watcher tasks on shutdown.

## Dev / Build Scripts (root)

```bash
pnpm dev:backend   # Rust backend
pnpm dev:web       # Web frontend
pnpm dev:all       # Rust backend + web

pnpm dev:peer1     # WEB_PORT=3000 BACKEND_STATS_PORT=46815 IROH_DATA_DIR=.data/iroh-peer1
pnpm dev:peer2     # WEB_PORT=3002 BACKEND_STATS_PORT=46817 IROH_DATA_DIR=.data/iroh-peer2

pnpm build         # build web + build:backend
pnpm test:backend  # cargo test --manifest-path packages/backend/Cargo.toml
```

## Migration Checklist

1. ✅ Rust backend scaffolded and wired.
2. ✅ API parity for node/shares/create/ticket/join.
3. ✅ File watcher ported.
4. ✅ `IROH_DATA_DIR` + graceful shutdown implemented.
5. ✅ Endpoint whitelist auth implemented.
6. ✅ Rust unit + integration tests added and passing.
7. ✅ Root scripts switched to Rust-default backend flow.
8. ✅ Legacy Node backend removed.
9. ✅ Backend directory renamed to `packages/backend`.

## Remaining Follow-ups

- Optional: add explicit rejection for malformed/empty `ticket.nodes` before import.
- Optional: persist trusted peers derived from accepted tickets so they survive restarts.
