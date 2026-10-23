# Analysis: Upgrade the Iroh Crate Family to 1.4.x

## Business Input

Upgrade the backend from the pinned pre-release `iroh = "=1.0.0-rc.0"` (plus `iroh-blobs 0.101.0`, `iroh-docs 0.99.0`, `iroh-gossip 0.99.0`) to the current stable family (`iroh 1.4.1`, `iroh-blobs 0.103.1`, `iroh-docs 0.101.0`, `iroh-gossip 0.101.0`), keeping behavior, so that production P2P stops depending on n0 canary relays, the tree sheds the rustls versions behind RUSTSEC-2026-0346..0349, and connection-path reporting is re-verified against current `RemoteInfo` semantics. Source: maintainer decision in the hosting thread (2026-10-23), after live evidence from the Story 66 deployment.

## Linked Work Items

- No GitHub issue — GGQPA-XXX placeholder.
- Story 67 — `requirements/[User-story-67]upgrade-iroh-family-to-1-4-x.md` (this change).
- Story 63/64/66 — the endpoint construction, identity persistence and deployment surfaces this migration touches.

## Project Fingerprint

- Rust workspace (`packages/backend`, edition 2024), axum HTTP + iroh P2P (QUIC), SQLite event store, Cedar policies; TypeScript web (`packages/web`) not affected.
- Toolchain via mise; tests via cargo-nextest (`pnpm test:backend`), `tests/common/` harness spins real endpoints with `RelayMode::Disabled` / `presets::Minimal` / `presets::N0`.
- Gates: lefthook pre-commit (fmt, clippy `-D warnings`, unit tests, openapi regen), CI (`check:openapi:generated`, `check:spec-links`, unit + integration + e2e, docker build + compose e2e, image publish).

## Relevant Codebase Surface

- `packages/backend/Cargo.toml` — version pins (`iroh = "=1.0.0-rc.0"`, satellites).
- `packages/backend/src/lib.rs` — `build_endpoint` (presets::N0, `.hooks()`, `.secret_key()`, `clear_ip_transports()`, `bind_addr*`), `load_or_create_secret_key`.
- `packages/backend/src/handlers/peer_api.rs` — `infer_connection_path_from_remote_info` (`RemoteInfo::addrs()`, `TransportAddrUsage::Active`, `is_relay()`, `is_ip()`).
- `packages/backend/src/services/invite_service.rs`, `handlers/join_pipeline.rs` — `iroh_docs::DocTicket` rebuild/validate (`DocTicket::new(capability, nodes)`).
- `packages/backend/src/services/share_service.rs` — doc creation/capabilities (`doc.share()`, per-space author).
- `packages/backend/src/sync/*`, `store/*`, `protocol/*` — docs/blob/gossip plumbing (announcement, multi-source download).
- `packages/backend/tests/common/{support,test_download_cluster}.rs`, `auth_hook.rs`, `join_pipeline_tests.rs`, `multi_source_download.rs` — endpoint builders with rc.0-era presets/relay-mode APIs.
- `specs/endpoint-runtime.md` — endpoint construction / bind port / identity spec.

## Domain Concepts

### Reuse

- `build_endpoint` (Story 63/64) — the single production endpoint factory; migration funnels through it.
- `ConnectionPath` enum and the peers/sharePeers API shapes — unchanged wire contract.
- The Story 66 two-host e2e harness (share → invite → redeem → sync + iptables byte counters) — the live verification method.

### Extend

- `infer_connection_path_from_remote_info` — semantics re-checked against the new `RemoteInfo`; corrected if the `usage() == Active` premise no longer holds.
- Test helpers in `tests/common/` — updated to the new preset/relay-mode builder surface, same behavior (relay disabled, loopback/memory lookup).

### Introduce

- None. No new domain concepts; this is a dependency migration.

### Business Rules

- No HTTP contract changes (`check:openapi:generated` must stay green).
- Identity semantics (Story 64) and bind semantics (Story 63) must remain: persisted `secret.key`, `IROH_BIND_PORT` pinning, dual-stack binds.
- Production must not reference `iroh-canary` infrastructure.

## Strategic Approach

### Candidates

1. **Direct family bump in one PR** — all four crates together, compile-driven fixes, full gates + live e2e. (S/M effort; the satellites require `iroh ^1` anyway, so the set moves atomically.)
2. **Two-step (iroh core first, satellites after)** — rejected: `iroh-docs 0.101` pulls `iroh-blobs ^0.103` transitively; splitting creates a mixed, untestable intermediate.
3. **Stay and backport only security fixes** — rejected: rc.0's relay set (canary) and transport fixes cannot be backported without forking iroh.

### Recommendation

Candidate 1 — one PR, family bumped together.

### Rationale

The crates are released as a compatible set (`iroh-docs 0.101` → `iroh-blobs ^0.103` → `iroh ^1`); the compile surface is broad but localized to endpoint/ticket/remote-info call sites; the 350-test suite plus the live two-host e2e give both static and behavioral coverage. The `connectionPath` question rides along: measure before/after and fix the inference in the same story if the API still supports it.

## Risks & Gaps

### Technical Risks

- Breaking builder/preset API (`presets::N0`, `BindOpts`, `clear_ip_transports`, `bind_addr*`) — mitigation: compile-driven; behavior pinned by Story 63/64 tests.
- `CustomAddr`/address serialization change (v1.1.0) — affects persisted/advertised addresses; mitigation: e2e re-run proves reconnection works; identity lives in `secret.key`, not addresses.
- "Dial keys, not IPs" (v1.0.0) addressing model — mitigation: our code dials via `EndpointAddr`/tickets, not raw IPs.
- Relay URL set change — both hosts upgrade together; no mixed-version support window.

### Product Risks

- Sync timing/behavior drift surprises operators — mitigation: the live e2e with byte counters is the acceptance gate.

### Knowledge Gaps

- Exact API diff for `RemoteInfo`/`TransportAddrUsage` between rc.0 and 1.4.1 (the compile + docs.rs will tell during implementation).
- Whether `cargo audit`/Dependabot flags the current tree today (evidence for the risk table exists either way via the 1.4.0 release note).

### Open Questions

- None blocking. Style choice to settle at implementation: `=1.4.1` (exact, status-quo pinning style) vs `1.4.1` (caret).

## Ready-for-Canvas Checklist

- [x] Goal unambiguous
- [x] In/out of scope defined
- [x] Concepts mapped to code
- [x] Approach chosen
- [x] Open questions resolved or explicitly deferred
