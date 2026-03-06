# Kinhive TODO

Last updated: 2026-03-06

## Migration to Rust Backend

- [x] Create Rust backend scaffold replacing Node.js backend (`packages/backend-rs`)
- [x] Implement `iroh-docs` + `iroh-blobs` for delta syncs (file watcher in `watcher.rs`)
- [x] Wire up Web UI to point to new Rust API endpoints (web server proxies `/api/*` to `BACKEND_STATS_PORT`)
- [x] Update build and run scripts: `pnpm dev:backend-rs`, `pnpm dev:all-rs`, `pnpm build:backend-rs`
- [x] Add multi-peer scripts for Rust backend: `pnpm dev:peer1-rs`, `pnpm dev:peer2-rs`
- [x] `IROH_DATA_DIR` env var honoured by Rust backend (absolute or workspace-relative)
- [x] Graceful shutdown on CTRL+C (stops all file watchers, closes Iroh endpoint)
- [x] Implement peer whitelist using `EndpointHooks` (`AuthHook` in `auth.rs`, open/strict modes via `kinhive_STRICT_AUTH`)
  - `shareJoin` automatically whitelists node IDs from the imported ticket
  - `nodeInfo` now reports `whitelistedPeers` count
  - Future: custom `kinhive-auth` ALPN for active authentication of connecting unknown peers
- [x] Remove / archive the old Node.js backend (`packages/backend`) once auth is in place

## Cleanups

- [x] Neutralize BitTorrent/WebTorrent leftover stub modules:
  - `packages/backend/src/Seeder.mts`
  - `packages/backend/src/PeerAuthExtension.mts`
  - `packages/backend/src/types/WebTorrentWrapper.mts`
- [x] Remove legacy sample directories/files (`packages/backend/ToSeed`, `trusted_peers.example.json`, `test-results/`)
- [x] Remove torrent-era type shims (`WebTorrentWrapper.mts`, `webtorrent.d.ts`)
- [x] Remove unused backend dependency: `minisearch`
- [x] Remove obsolete root scripts/env (tracker/seeder)
- [x] Update Playwright webServer env to use `IROH_DATA_DIR`
- [x] Remove unused backend dependency: `@noble/ed25519` (and neutralize `PeerAuth.mts`)
- [x] Search for and remove remaining torrent-centric identifiers in UI (file names, symbols)

## Functionality

- [x] Implement basic share data model beyond `meta:name` (e.g. shared root path)
- [ ] Add share permissions model (beyond ticket capability) if needed by UX/docs
- [ ] Implement “local merges appear in same UI view” (overlay/merge semantics)
- [x] Add multi-peer local dev scripts (two peers with separate ports + separate `IROH_DATA_DIR`)

## Migration Finish Plan (2026-03-06)

- [x] Make Rust backend scripts the default (`dev:backend`, `dev:all`, `dev:peer1`, `dev:peer2`)
- [x] Remove root test script dependency on old Node backend (`test:backend` now runs Rust tests)
- [x] Archive/remove `packages/backend`
- [x] Update top-level README and worklog to Rust-first architecture
- [x] Re-validate: Rust tests + workspace build

## Tests (add gradually)

- [x] Create share + generate ticket (Playwright)
- [x] Backend router: shareCreate/shareTicket/shareJoin (node:test)
- [ ] UI join-via-ticket (Playwright) once we have a reliable multi-peer harness (current container setup makes real peer joins flaky)
- [ ] Optional: verify `nodeInfo` returns a node id and address (Playwright via API call or UI surface)
