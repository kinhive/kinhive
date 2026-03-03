# Iroh Rewrite Worklog

Status: in progress (Moving to Native Rust Iroh implementation).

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
