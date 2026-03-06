# Kinhive TODO

Last updated: 2026-03-06

## Open: Functionality

- [ ] Share permissions model: R/O vs R/W enforcement at the API layer (beyond the ticket capability flag). Currently `shareTicket` accepts `mode` but there is no server-side enforcement per request.
- [ ] Local-merge UI: synced peers' changes appear in the same view (overlay/merge semantics, requires UI work).

## Open: Authentication (kinhive-auth ALPN)

- [ ] Implement `kinhive-auth` ALPN: custom ALPN string + capability token exchange over the first iroh stream.
  - Capability token: BLAKE3 of `"kinhive-auth-v1" || namespace_secret.as_bytes() || unix_minute`
  - 1-RTT flow: after TLS handshake, open `kinhive-auth` stream, send token, receive ACK or REJECT.
  - 0-RTT reconnect: use `IncomingZeroRttConnection` — note `remote_id()` may be empty during 0-RTT phase.
- [ ] Replay protection: reject tokens outside ±60-second window (constant-time comparison).
- [ ] Explicit `ticket.nodes` guard: fail fast if `ticket.nodes` is empty before calling `shareJoin` (prevents silent no-op whitelist update).

## Open: Tests

- [ ] UI join-via-ticket (Playwright) — blocked on reliable multi-peer harness (container setup makes real peer joins flaky).
- [ ] Optional: verify `nodeInfo` returns a valid node ID and address (Playwright or direct API call).

## Doc Inconsistencies

- [x] `docs/03-connection-security.md`: rewrote entirely — ticket model corrected, 1-RTT/0-RTT flows documented, in-TLS auth moved to Future Enhancement.
- [ ] `docs/01-content-sharing.md`: add "design only / not yet implemented" disclaimer at top.
- [ ] `docs/02-backup-space.md`: add "design only / not yet implemented" disclaimer at top.
- [ ] `docs/p2p-media.sharing-architecture.md`: remove inline Part 3 fabrications, fix duplicate sections, update phase plan.

## Research Notes: iroh 0-RTT Auth

Based on iroh 0.96.1 source:

- iroh exposes 0-RTT APIs: `Connecting::into_0rtt()` → `OutgoingZeroRttConnection`; `Incoming::into_0rtt()` → `IncomingZeroRttConnection`.
- TLS early data enabled by default (`enable_early_data = true`, `max_early_data_size = u32::MAX` in `tls.rs`).
- **0-RTT only on reconnections** — requires a cached TLS session ticket; first connections are always 1-RTT.
- `EndpointHooks` only has `before_connect` (outgoing, no peer ID) and `after_handshake` (post-TLS). No pre-handshake hook for incoming connections.
- `IncomingZeroRttConnection::remote_id()` is documented as "may not be set yet" during the 0-RTT phase.
- **rustls explicitly rejects custom TLS extensions** ("OpenSSL allows this … we don't support it").
- **iroh TLS is internal**: `TlsConfig` is built inside iroh; `Endpoint::Builder` has no method to swap the `ClientCertVerifier`.
- Conclusion: true in-handshake auth is blocked by both rustls and iroh APIs. Custom `kinhive-auth` ALPN (first stream after TLS) is the correct path forward.

## Completed

- [x] Migrate backend from Node.js to Rust (`packages/backend`).
- [x] Implement `iroh-docs` + `iroh-blobs` for delta syncs (file watcher in `watcher.rs`).
- [x] Wire up Web UI to point to new Rust API endpoints (web server proxies `/api/*` to `BACKEND_STATS_PORT`).
- [x] Update build and run scripts: `pnpm dev:backend`, `pnpm dev:all`, `pnpm build:backend`.
- [x] Add multi-peer scripts: `pnpm dev:peer1`, `pnpm dev:peer2`.
- [x] `IROH_DATA_DIR` env var honoured by Rust backend (absolute or workspace-relative).
- [x] Graceful shutdown on CTRL+C (stops all file watchers, closes iroh endpoint).
- [x] Implement peer whitelist using `EndpointHooks` (`AuthHook` in `auth.rs`, open/strict modes via `kinhive_STRICT_AUTH`).
  - `shareJoin` automatically whitelists node IDs from the imported ticket.
  - `nodeInfo` reports `whitelistedPeers` count.
- [x] Neutralize BitTorrent/WebTorrent leftover stub modules (legacy backend).
- [x] Remove legacy sample directories/files (`ToSeed`, `trusted_peers.example.json`).
- [x] Remove torrent-era type shims, unused backend dependencies.
- [x] Remove / archive the old Node.js backend.
- [x] Create share + generate ticket (Playwright test).
- [x] Backend integration tests: shareCreate/shareTicket/shareJoin (Rust tests in `packages/backend/tests/`).
- [x] Fix lint-staged to not pass `.md`/`.yaml`/`.yml` to Biome (Biome 2.4.6 exits non-zero on unknown file types when passed explicitly).
- [x] Fix `biome.json` schema version (2.4.4 → 2.4.6).

