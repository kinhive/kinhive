# Analysis: Iroh UDP Bind Port Pinning

## Business Input

Source: authoritative design brief for change "Iroh UDP bind port pinning" (user-provided; no external requirements file).

- **Goal (one sentence):** Let operators pin the Iroh QUIC/UDP socket to a fixed port via an optional `IROH_BIND_PORT` env var so that static per-user UDP port forwarding on shared-IPv4 VPS hosts yields reachable direct inbound QUIC.
- **In scope:** optional `IROH_BIND_PORT` (u16) env var; pinned dual-stack wildcard bind (IPv4 required, IPv6 best-effort); `build_endpoint` factored out of `create_app_with_state()` in `packages/backend/src/lib.rs`; env parsing helper with `env_parse`-style silent fallback; startup log of the effective bind; fail-fast on port conflict; env-var documentation where `IROH_DATA_DIR` is documented (root `README.md`, `packages/backend/README.md`); unit tests + one integration test.
- **Out of scope:** node identity persistence (Story 64), container/CI deployment (Story 65), advertising external addresses (iroh `external_addr`), TLS/HTTP ports.
- **Linked work items:** none — no GitHub/ADO issue exists (GGQPA-XXX placeholder).
- **Constraints:** no behavior change when the env var is unset; invalid values silently fall back to default (repo convention); startup overhead negligible; fail-fast on port conflict (loud error, never silent rebind).

## Linked Work Items

- No GitHub issue — GGQPA-XXX placeholder
- User Story 63 — Pin Iroh QUIC/UDP Bind Port (IROH_BIND_PORT)

## Project Fingerprint

- **Stack:** Rust backend (axum + Iroh `1.0.0-rc.0` pinned exactly in `packages/backend/Cargo.toml` + SQLite + Cedar) in `packages/backend`; TypeScript web (Ripple/TSRX) in `packages/web`; pnpm monorepo orchestrated by turbo; Cargo workspace with `target/` at repo root.
- **Entry points:** `packages/backend/src/main.rs` (env-driven server run: `IROH_DATA_DIR`, `IROH_PEER_WHITELIST`, `BACKEND_STATS_PORT`, tracing init), `packages/backend/src/lib.rs` (`create_app` / `create_app_with_state` / `create_app_from_endpoint` app factory; `ServerHandles`).
- **Testing conventions:** cargo-nextest (`pnpm test:backend`; one process per test → env manipulation is safe), integration tests in `packages/backend/tests/` with a `tests/common/` harness, `#[cfg(test)]` unit modules in-source; CI `check:spec-links` requires a `/// Spec: specs/<section>.md § "<heading>"` line above `#[test]` in backend test files.
- **Config conventions:** `packages/backend/src/config.rs` `AppConfig::from_env()` — env vars named `{MODULE}_{PARAMETER}`, parsed via `env_parse::<T>()` (missing/invalid silently falls back to defaults), documented in a doc-comment table; `WatcherRuntimeConfig` follows the same pattern.
- **Persistence/integration surfaces:** Iroh endpoint (QUIC/UDP transport), iroh-docs/gossip/blobs sub-protocols routed by ALPN, SQLite stores under `IROH_DATA_DIR`.

## Relevant Codebase Surface

- `packages/backend/src/lib.rs` (≈267–276) — `create_app_with_state()` builds the endpoint: `Endpoint::builder(presets::N0).hooks(auth_hook.clone()).bind()` with no bind address; the change's core site.
- `packages/backend/src/lib.rs` — `create_app_from_endpoint()` (test hook for pre-built endpoints), `ServerHandles { pub endpoint: Endpoint, ... }` (the integration test reads `handles.endpoint.bound_sockets()`), `run()`/`main.rs` env handling for `IROH_DATA_DIR` and `IROH_PEER_WHITELIST` (naming precedent for `IROH_*` vars).
- `packages/backend/src/config.rs` — `env_parse` silent-fallback convention and the env-var documentation table pattern to follow.
- `packages/backend/Cargo.toml` — `iroh = "=1.0.0-rc.0"` (builder pre-configured with IPv4 `0.0.0.0:0` and IPv6 `[::]:0` sockets; provides `clear_ip_transports()`, `bind_addr()`, `bind_addr_with_opts()`, `BindOpts::set_is_required()`).
- `packages/backend/tests/` — integration test placement; `tests/common/` harness helpers for app construction.
- `README.md` (backend env-var table, `IROH_DATA_DIR` row ≈ line 177) and `packages/backend/README.md` (dev command example with `IROH_DATA_DIR=...`, line 21) — where `IROH_BIND_PORT` documentation goes.

## Domain Concepts

### Reuse

- **`env_parse` silent-fallback env parsing** (`packages/backend/src/config.rs`) — reuse the convention (and its test shape) for `IROH_BIND_PORT`; missing/invalid ⇒ default behavior.
- **`IROH_*` env-var family** (`IROH_DATA_DIR`, `IROH_PEER_WHITELIST` in `main.rs`/README) — `IROH_BIND_PORT` extends this family; naming is already established.
- **`create_app_from_endpoint` / `ServerHandles.endpoint`** (`packages/backend/src/lib.rs`) — existing seams the integration test uses to observe the bound sockets.

### Extend

- **Endpoint construction in `create_app_with_state()`** (`packages/backend/src/lib.rs`) — extended from "always ephemeral wildcard" to "pinned port when configured, ephemeral otherwise"; still the same concept (one place that builds the Iroh endpoint), just factored into a `build_endpoint` helper.
- **Startup observability** — the existing `tracing::info` startup logging (structured logging convention, Story 31) gains one line reporting the effective bind.

### Introduce

- **`build_endpoint` helper** (`packages/backend/src/lib.rs`) — purpose: isolate bind-address policy from app wiring; justified because endpoint construction is now conditional (pinned vs ephemeral) and would otherwise bloat `create_app_with_state()`.
- **`IROH_BIND_PORT` parse helper** (in `lib.rs` beside `build_endpoint`) — purpose: `IROH_BIND_PORT` → `Option<u16>` with the repo's silent-fallback convention; kept in `lib.rs` (not `AppConfig`) because the endpoint is built before `AppConfig::from_env()` runs.

### Business Rules

- Unset or invalid `IROH_BIND_PORT` ⇒ behavior identical to today (wildcard `0.0.0.0:0` + `[::]:0`, ephemeral ports).
- Valid `IROH_BIND_PORT` ⇒ IPv4 `0.0.0.0:<port>` bind is **required**; IPv6 `[::]:<port>` bind is **best-effort** and must never fail startup on IPv6-less hosts.
- Pinned port already in use ⇒ startup **fails loudly** (iroh `BindError` via `anyhow`); never silently picks another port.
- Invalid values silently fall back to default — never a hard error (repo-wide `env_parse` rule).

## Strategic Approach

### Candidates

1. **A — Pinned-port builder path in a factored `build_endpoint` helper (recommended).** Factor endpoint construction out of `create_app_with_state()`; when `IROH_BIND_PORT` parses to `Some(port)`, call `clear_ip_transports()` + `bind_addr(0.0.0.0:<port>)` + `bind_addr_with_opts([::]:<port>, BindOpts::default().set_is_required(false))`; otherwise leave today's `Endpoint::builder(presets::N0)` path untouched. Key changes: `lib.rs` (+2 helpers), tests, README docs. Trade-offs: minimal surface, exact behavior preservation when unset; touches the hot app-factory path but only additively. Effort: **S**.
2. **B — Extend `AppConfig` with an `iroh_bind_port: Option<u16>` field.** Centralizes config in `config.rs`. Trade-offs: the endpoint is built **before** `AppConfig::from_env()` runs in `create_app_from_state`, so this forces a config-read reorder or a duplicate parse; larger blast radius (config tests, doc table) for one parameter. Effort: **M**.
3. **C — Runtime rebind / port retry (try N ports).** Convenience for operators. Trade-offs: directly contradicts the fail-fast business rule (a silently different port is unforwardable and misleads ops). Rejected. Effort: **M**.

### Recommendation

Candidate A — pinned-port builder path in a factored `build_endpoint` helper.

### Rationale

A matches the brief exactly and keeps the unset path byte-for-byte identical to today (zero regression risk). `AppConfig` is deliberately avoided as the home for the parameter because endpoint construction precedes config loading in the current flow (Candidate B's trade-off), and the repo already has `IROH_*` vars parsed directly in `main.rs`/`lib.rs`. Candidate C violates the stated fail-fast rule.

## Risks & Gaps

### Technical Risks

- **Port conflict at startup** — mitigation: fail-fast, propagate iroh `BindError` through `anyhow`; loud operator-visible error.
- **IPv6-less hosts** — mitigation: IPv6 bind is best-effort (`BindOpts::default().set_is_required(false))`); only IPv4 is required.
- **Test flakiness from env manipulation** — mitigation: cargo-nextest runs one process per test, so `set_var` is safe; pick a free ephemeral port first, then pin it.
- **iroh `1.0.0-rc.0` API drift** (`clear_ip_transports` / `bind_addr_with_opts` / `BindOpts` signatures) — mitigation: verify against the pinned crate's docs at implementation time; the dependency is exact-pinned so behavior is fixed.

### Product Risks

- **Operators expect pinned port ⇒ stable node address** — the NodeId still derives from a regenerated secret key each start, so the address changes anyway; UNMITIGATED here by scope (Story 64 owns identity persistence); the story text flags this explicitly.
- **Docker/CI compose passes a port the container does not expose** — UNMITIGATED here by scope (Story 65); no compose changes in this story.

### Knowledge Gaps

- The CI `check:spec-links` gate requires a `/// Spec: specs/<section>.md § "<heading>"` line above `#[test]` in backend test files, but `specs/` has no networking section (only `authorization.md`, `space-identity.md`, `sync-reconciliation.md`, `ticket-lifecycle.md`, `ui-components.md`, `watcher-behavior.md`, `web-infrastructure.md`). RESOLVED at design time: add a new living spec `specs/endpoint-runtime.md` with section `§ "UDP Bind Port Pinning"` and link the new tests to it.

### Open Questions

- None. All design decisions were resolved (env var name, bind semantics, fallback rules, fail-fast rule, file structure, tests), and the spec-link target is settled at design time: the new `specs/endpoint-runtime.md` section `§ "UDP Bind Port Pinning"`.

## Ready-for-Canvas Checklist

- [x] Goal unambiguous
- [x] In/out of scope defined
- [x] Concepts mapped to code
- [x] Approach chosen
- [x] Open questions resolved or explicitly deferred (spec-link target deferred to implementation)
