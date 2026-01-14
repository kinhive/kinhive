# Iroh Rewrite Worklog

Status: in progress (WebTorrent removal + Iroh shares).

## Decisions

- **TypeScript integration**: use the Node.js bindings published as `@number0/iroh` (from `n0-computer/iroh-ffi`).
  - Rationale: provides a JS/TS API while keeping the implementation in the upstream project; no Rust code in this repo.
  - Note: install may download prebuilt binaries or compile locally (toolchain-dependent).
- **Tickets UX**: copy/paste only (no QR).
- **Views**: R/O peers see a **merged view** of shared doc state + local-only overlay.

## Requirements (from docs)

- Connection security: ticket-gated connections, early reject, uniform failure behavior, no public discovery.
- Content sharing: per-directory directional trust, R/O vs R/W enforcement, CRDT metadata for directory listings, content-addressed blobs.

## Implementation Plan (high level)

1. Remove BitTorrent/WebTorrent/tracker usage.
2. Add Iroh dependency and a backend wrapper module.
3. Replace torrent-shaped tRPC routes with share-shaped routes.
4. Update web UI to show shares and tickets.
5. Add local multi-peer dev runner and a minimal e2e scenario.

## Local Multi-Peer Testing

Goal: run Peer A and Peer B concurrently on one machine.

- Run **two stacks** with different ports:
  - Peer A: `WEB_PORT=3000`, `BACKEND_STATS_PORT=46815`
  - Peer B: `WEB_PORT=3002`, `BACKEND_STATS_PORT=46817`
- Use **separate Iroh state directories** per peer (e.g. `IROH_DATA_DIR=.data/peer-a` and `.data/peer-b`).
- Share ticket: copy from Peer A UI → paste into Peer B UI.

(Once implemented, we will add scripts in the repo root to run these easily.)
