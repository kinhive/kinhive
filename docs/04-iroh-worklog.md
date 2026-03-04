# Iroh Rewrite Worklog

Status: **Phase 2 complete** — native Rust backend operational + peer whitelist auth. Next: archive Node.js backend.

## What Is Done

### packages/backend-rs

A fully native Rust backend (`axum` + `iroh`) replaces the old `iroh-ffi` Node.js backend.

| File | Purpose |
|------|---------|
| `src/main.rs` | Axum HTTP server, Iroh node init, startup watcher restore, graceful shutdown |
| `src/watcher.rs` | `WatcherManager` — spawns per-doc tokio tasks that poll the filesystem every 2 s and sync changes into `iroh-docs`/`iroh-blobs` |

**Dependency versions that work together** (avoiding `redb`/`crypto-common` trait mismatches):
```toml
iroh         = "0.96.1"
iroh-blobs   = "0.98.0"
iroh-docs    = "0.96.0"
iroh-gossip  = "0.96.0"
```

### API Endpoints

| Method | Path | Description |
|--------|------|-------------|
| `GET`  | `/api/nodeInfo` | Real node ID, relay URL, direct IPs, active watcher count |
| `GET`  | `/api/sharesList` | Lists all `iroh-docs` namespaces with metadata |
| `POST` | `/api/shareCreate` | Creates a new doc, writes metadata keys, optionally starts file watcher |
| `POST` | `/api/shareTicket` | Generates a shareable `DocTicket` string |
| `POST` | `/api/shareJoin`   | Imports a ticket, optionally starts file watcher |

### File Watcher (`watcher.rs`)

- `WatcherManager::start_watcher(doc_id, root_path)` — spawns a tokio task.
- Polls every **2 seconds** via `walkdir` (matching the old TS poll interval).
- Changed/new files → `doc.set_bytes(author, "file:<rel>", content)` + `"meta:file:<rel>"` JSON metadata.
- Deleted files → `doc.del(author, ...)` for both keys.
- `stop_all()` aborts all tasks on CTRL+C.

### Dev Scripts (workspace root `package.json`)

```
pnpm dev:backend-rs      # cargo run from workspace root
pnpm dev:all-rs          # Rust backend + web, via concurrently
pnpm build:backend-rs    # cargo build --release
pnpm dev:peer1-rs        # Peer A on ports 3000/46815
pnpm dev:peer2-rs        # Peer B on ports 3002/46817
```

### Environment

The Rust backend reads `BACKEND_STATS_PORT` and `IROH_DATA_DIR` from the environment (or from `packages/backend/.env.local` as a fallback). `IROH_DATA_DIR` may be absolute or relative to the workspace root.

## Decisions

- **Backend rewritten in Rust**: We dropped `iroh-ffi` in Node.js in favour of a native Rust backend that connects directly to the Iroh networking stack.
- **Incremental/Differential File Syncing**: `iroh-docs` acts as the pointer/metadata engine; `iroh-blobs` handles the actual mutable file chunks. When a file changes, its bytes are imported into the Blobs layer, then the `iroh-docs` entry is updated to point to the new Blob hash. Peers receive the document change instantly, then stream only the new blob chunks.
- **Authentication with Hooks** (`auth.rs`): `AuthHook` implements `EndpointHooks` with an `Arc<RwLock<HashSet<EndpointId>>>` whitelist.
  - **Open mode** (default): all peers accepted; logs each iroh-protocol connection.
  - **Strict mode** (`kinhive_STRICT_AUTH=1`): only whitelisted `EndpointId`s may use iroh ALPNs; unknown peers are rejected with QUIC error 403.
  - `shareJoin` automatically calls `state.auth.allow(node_addr.id)` for every `EndpointAddr` in the imported ticket.
  - `nodeInfo` reports `whitelistedPeers` count.
  - Future: custom `kinhive-auth` ALPN so connecting unknown peers can authenticate before data sync begins.
- **Tickets UX**: copy/paste only (no QR).
- **Views**: R/O peers see a merged view of shared doc state + local-only overlay.

## Requirements (from docs)

- Connection security: ticket-gated connections, `EndpointHooks`-based early reject, uniform failure behaviour, no public discovery.
- Content sharing: per-directory directional trust, R/O vs R/W enforcement, CRDT metadata for directory listings, content-addressed blobs for efficient diffing.

## Implementation Plan

1. ✅ Set up DevContainer to include the Rust Toolchain.
2. ✅ Scaffold initial Rust backend connecting to Iroh (`packages/backend-rs`).
3. ✅ Implement `iroh-docs` + `iroh-blobs` file syncing with a polling watcher.
4. ✅ All five API endpoints functional; web UI proxies through unchanged.
5. ✅ `IROH_DATA_DIR` env var, graceful shutdown, multi-peer dev scripts.
6. ✅ Implement `EndpointHooks` auth whitelist (`AuthHook`, open/strict modes, auto-whitelist on `shareJoin`).
7. ⬜ Remove / archive the old Node.js backend once auth is in place.

## Local Multi-Peer Testing

Goal: run Peer A and Peer B concurrently on one machine.

```bash
# Terminal 1
pnpm dev:peer1-rs   # WEB_PORT=3000 BACKEND_STATS_PORT=46815 IROH_DATA_DIR=.data/iroh-peer1

# Terminal 2
pnpm dev:peer2-rs   # WEB_PORT=3002 BACKEND_STATS_PORT=46817 IROH_DATA_DIR=.data/iroh-peer2
```

Share ticket: copy from Peer A UI → paste into Peer B UI.

## Decisions

- **Backend rewritten in Rust**: We are dropping `iroh-ffi` in Node.js in favor of a native Rust backend that connects directly to the Iroh networking stack.
  - Rationale: Gives us access to the latest Iroh features, exact control over `EndpointHooks` for authentication, and better performance. Connect to the frontend via adapted API source.
- **Incremental/Differential File Syncing**: We will orchestrate `iroh-docs` as the pointer/metadata engine and `iroh-blobs` for the actual mutable file chunks.
  - When a file changes, the new file bytes are imported into the Blobs layer (which efficiently chunks the file using Bao trees).
  - Then, the `iroh-docs` layer is updated to point the file path key to the new Blob's ID.
  - Connected peers receive the Document change instantly, then seamlessly stream only the new blob chunks via the Blobs layer.
- **Authentication with Hooks**: We will use custom `EndpointHooks` to validate connections.
  - The client will first connect on a custom "Authentication Protocol" ALPN and exchange a token.
  - The server's `IncomingAuthHook` will dynamically whitelist the client's `EndpointId`.
  - Upon a successful handshake, subsequent connections to the main application data ALPN will be instantly processed or rejected by the `after_handshake` hook, depending on the whitelist presence. This achieves a firewall-like capability separate from the application logic.
- **Tickets UX**: copy/paste only (no QR).
- **Views**: R/O peers see a **merged view** of shared doc state + local-only overlay.

## Requirements (from docs)

- Connection security: ticket-gated connections, `EndpointHooks`-based early reject, uniform failure behavior, no public discovery.
- Content sharing: per-directory directional trust, R/O vs R/W enforcement, CRDT metadata for directory listings, content-addressed blobs for efficient diffing.

## Implementation Plan (high level)

1. Set up DevContainer to include the Rust Toolchain (done).
2. Remove `iroh-ffi` and associated Node.js backend logic.
3. Scaffold initial Rust backend connecting to Iroh with the EndpointHooks authentication pattern.
4. Implement `iroh-docs` combined with `iroh-blobs` to solve the mutable file syncing incrementally.
5. Update web UI to call the new Rust backend APIs.
6. Add local multi-peer testing logic for the new binaries.

## Local Multi-Peer Testing

Goal: run Peer A and Peer B concurrently on one machine.

- Run **two stacks** with different ports:
  - Peer A: `WEB_PORT=3000`, `BACKEND_STATS_PORT=46815`
  - Peer B: `WEB_PORT=3002`, `BACKEND_STATS_PORT=46817`
- Use **separate Iroh state directories** per peer (e.g. `IROH_DATA_DIR=.data/peer-a` and `.data/peer-b`).
- Share ticket: copy from Peer A UI → paste into Peer B UI.

(Once implemented, we will add scripts in the repo root to run these easily.)
