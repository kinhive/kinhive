# Kinhive TODO

Last updated: 2025-12-22

## Migration to Rust Backend

- [ ] Create Rust backend scaffold replacing Node.js backend
- [ ] Implement robust auth whitelist using `EndpointHooks` and a custom ALPN
- [ ] Migrate `iroh-ffi` usage over to native `iroh-docs` + `iroh-blobs` for delta syncs
- [ ] Wire up Web UI to point to new API endpoints using appropriate protocols
- [ ] Update build and run scripts to support cargo builds rather than just `pnpm` workspace tooling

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

## Tests (add gradually)

- [x] Create share + generate ticket (Playwright)
- [x] Backend router: shareCreate/shareTicket/shareJoin (node:test)
- [ ] UI join-via-ticket (Playwright) once we have a reliable multi-peer harness (current container setup makes real peer joins flaky)
- [ ] Optional: verify `nodeInfo` returns a node id and address (Playwright via API call or UI surface)
