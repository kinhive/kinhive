# User Story 67: Upgrade the Iroh Crate Family to 1.4.x

## Status

- State: Done
- Readiness: Shipped via PR #52 (commit 3f99c8b, iroh family 1.4.x). Live gates measured on the two-host deployment 2026-10-28 — all three PASS; closed as Done.
- Live gate results (two-host deployment, 2026-10-28):
  - Relay gate — PASS: the runtime reports the production n0 relay (nodeInfo `relayUrl` `euc1-1.relay.n0.iroh.link`) and zero `iroh-canary` log lines after the 2026-10-28 deploy (the 773/794 older canary lines predate the deploy).
  - ConnectionPath gate — PASS: `GET /api/peers` reports `direct` on both hosts instead of the old stuck `unknown`, re-measured live.
  - File sync gate — PASS on fresh shares: create share + invite + redeem — initial sync under 10 s and incremental adds under 10 s, byte counts match.
- Defect found outside this story's scope during the live gate: after a backend restart, live sync for EXISTING shares never resumes — filed as Story 85 (`[User-story-85]restart-stops-live-sync.md`).
- Related: Story 63 (bind port pinning), Story 64 (node identity), Story 66 (Ansible deployment); `connectionPath` reporting fixed and verified in this story's live gate (see above).

## Story

As a maintainer self-hosting Kinhive on real VPSes,
I want the backend on the current stable iroh crate family (`iroh 1.4.1`, `iroh-blobs 0.103.1`, `iroh-docs 0.101.0`, `iroh-gossip 0.101.0`),
so that peer-to-peer traffic runs on n0's production relay infrastructure instead of the canary relays hard-coded in the `1.0.0-rc.0` preset, the dependency tree stops carrying the rustls versions affected by RUSTSEC-2026-0346..0349, and the connection-path reporting is re-measured against current `RemoteInfo` semantics.

## Problem

`packages/backend/Cargo.toml` pins `iroh = "=1.0.0-rc.0"` — a **pre-release** eight releases behind (rc.1, 1.0.0–1.0.3, 1.1.0, 1.2.0, 1.3.0, 1.4.0, 1.4.1; latest published 2026-10-21). The satellite crates are equally stale (`iroh-blobs 0.101.0` → 0.103.1, `iroh-docs 0.99.0` → 0.101.0, `iroh-gossip 0.99.0` → 0.101.0); the newer satellites require `iroh ^1`, so the family upgrades as one coherent set.

Concrete costs of staying on rc.0:

1. **Canary relays in production.** `presets::N0` in rc.0 resolves to `relay.n0.iroh-canary.iroh.link` — observed live on both production hosts (`home is now relay https://euc1-1.relay.n0.iroh-canary.iroh.link./` in `backend-rs` logs). iroh v1.0.0's release notes: "Update relay urls to 1.0 stable" (#4341). Relay fallback/discovery rides on infrastructure explicitly not meant for production.
2. **Known-vulnerable TLS stack.** iroh v1.4.0 updates `rustls` to fix RUSTSEC-2026-0346, -0347, -0348, -0349; the rc.0 tree pulls the affected versions.
3. **Missing transport fixes**: relay reconnect backoff and rate-limit warnings (1.1.0), relay-less LAN address advertisement on network change (1.4.0), transport recv-error handling (1.0.0).
4. **Possible reporting bug root cause.** `GET /api/peers` reports `connectionPath: "unknown"` even during active transfers; `infer_connection_path_from_remote_info` (`packages/backend/src/handlers/peer_api.rs`) keys on `RemoteInfo::addrs() … usage() == TransportAddrUsage::Active`, semantics that may have changed since rc.0.

Documented breaking changes on the way (release notes): "Dial keys, not IPs" addressing model (v1.0.0), relay URL set update (v1.0.0), `CustomAddr` serialization fix (v1.1.0), "Update to 1.0 dependencies" (v1.0.0).

## Desired Outcome

- `packages/backend/Cargo.toml` requires `iroh = "1.4.1"` (or a caret range pinned by policy), `iroh-blobs = "0.103.1"`, `iroh-docs = "0.101.0"`, `iroh-gossip = "0.101.0"`; `Cargo.lock` regenerated (`cargo update` for the workspace).
- All compile breaks from the migration are resolved without weakening behavior: endpoint construction (`build_endpoint` in `packages/backend/src/lib.rs` — `presets::N0`, `.hooks()`, `.secret_key()`, `clear_ip_transports()`, `bind_addr*`), `SecretKey` persistence (Story 64), `RemoteInfo`/`TransportAddrUsage` inference in `peer_api.rs`, `iroh_docs` ticket/capability handling (`DocTicket`, `share()`), `iroh_blobs` `FsStore`/`BlobsProtocol`, `iroh_gossip` wiring, and the test helpers in `packages/backend/tests/common/` (relay mode, presets).
- Runtime logs show **production** relay URLs — no `iroh-canary` anywhere.
- `connectionPath` is re-measured live during a transfer; if it still reports `unknown`, the inference is corrected against the new `RemoteInfo` API in this story (preferred) or split to its own story with an explicit note here.
- Full local gate green (`cargo fmt --check`, `cargo clippy --tests -- -D warnings`, `pnpm test:backend` — 350+ tests) and the two-host e2e from Story 66 re-run successfully.

## Migration Plan

1. Bump the four `Cargo.toml` requirements and run `cargo update` (the lockfile moves within the new pins).
2. Fix compile errors module by module, keeping behavior: `lib.rs` (endpoint construction), `handlers/peer_api.rs` (RemoteInfo inference), `services/invite_service.rs` + `handlers/join_pipeline.rs` (DocTicket rebuild/validate), `services/share_service.rs` (doc/capability APIs), `sync/*`, `store/*`, `protocol/*`.
3. Update tests: `packages/backend/tests/common/support.rs`, `auth_hook.rs`, `join_pipeline_tests.rs`, `multi_source_download.rs`, `test_download_cluster.rs` (presets/relay-mode API drift).
4. Run the full verification checklist (fmt, clippy, nextest; `check:openapi:generated` must stay green — this story changes no HTTP contract).
5. Deploy to the two hosts with the Story 66 Ansible playbook (images rebuilt by `ci.yml`'s Docker Image Publish after merge) and re-run the share→invite→redeem e2e with byte-counter verification.
6. If `RemoteInfo` semantics changed the connection-path picture, update `specs/endpoint-runtime.md` and `peer_api.rs` inference together.

## Verification

- `cargo tree -i rustls` (or `cargo audit`) shows no RUSTSEC-2026-0346..0349-affected rustls versions.
- Full backend suite green: `pnpm test:backend`, `cargo clippy --tests -- -D warnings`, `cargo fmt --check`.
- `pnpm check:openapi:generated` green (no API drift).
- Live on both hosts: `docker logs` free of `iroh-canary`; file sync works; `GET /api/peers` `connectionPath` reflects the real transport during a transfer (`Direct`/`Relay`, not stuck at `unknown`).

## Risks

- **Breaking API surface** — mitigated by compile-driven migration plus the existing 350-test suite; the domain logic sits behind the touched modules.
- **Behavioral drift in sync/transport timing** — mitigated by the two-host e2e re-run (files sync, byte counters show direct paths).
- **Peer compatibility during rollout** — both hosts are ours and upgrade together; no mixed-version window to support.
- **`Cargo.toml` pins vs `=` policy** — today's pin is exact (`=1.0.0-rc.0`); decide `=1.4.1` (status quo style) vs `1.4.1` (caret) at implementation and note it in the PR.
- **Test helpers rely on rc.0-era presets** (`presets::Minimal`, `RelayMode::Disabled`, memory lookup) — churn expected in `tests/common/`.

## Out of Scope

- Self-hosted relays or disabling n0 relay fallback.
- UI work beyond making `connectionPath` truthful.
- Tier-1 dependency updates unrelated to the iroh family.
- Windows/non-unix support.

## Acceptance Criteria

- [ ] Given `packages/backend/Cargo.toml`, When inspected, Then the iroh family requirements are the 1.4.x set (`iroh 1.4.1`, `iroh-blobs 0.103.1`, `iroh-docs 0.101.0`, `iroh-gossip 0.101.0`) and `Cargo.lock` resolves them.
- [ ] Given the workspace, When `cargo clippy --tests -- -D warnings`, `cargo fmt --check` and `pnpm test:backend` run, Then all are green (350+ tests).
- [ ] Given the workspace, When checked, Then no dependency resolves to a rustls version affected by RUSTSEC-2026-0346..0349.
- [ ] Given `pnpm check:openapi:generated`, When run, Then it passes (no HTTP contract change).
- [ ] Given both production hosts after deploy, When logs are read, Then relay URLs are the production n0 set and no `iroh-canary` string appears.
- [ ] Given a file transfer between the hosts, When `GET /api/peers` is polled mid-transfer, Then `connectionPath` reports the real transport (`Direct` or `Relay`), not `unknown`.
- [ ] Given the two-host e2e (share → invite → redeem → sync), When run post-upgrade, Then files sync and the iptables byte counters still show predominantly direct traffic.
- [ ] Given `specs/endpoint-runtime.md`, When reviewed, Then any changed endpoint/identity semantics are reflected (or an explicit "unchanged" note is recorded).
