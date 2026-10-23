# User Story 63: Pin Iroh QUIC/UDP Bind Port (IROH_BIND_PORT)

## Status

- State: Implemented
- Readiness: Implemented and verified — `build_endpoint` pins IPv4 `0.0.0.0:<port>` (required) + IPv6 `[::]:<port>` (best-effort) when `IROH_BIND_PORT` is set; unit + integration tests (`packages/backend/tests/iroh_bind_port.rs`), spec `specs/endpoint-runtime.md`, README docs. Full suite green (344 passed, 7 skipped; clippy/fmt clean). Manual VPS check deferred to Story 65's deployment.
- Related: Story 64 (persistent node identity), Story 65 (deployment)

## Story

As a backend operator running Kinhive on a VPS with shared IPv4 and static port forwarding,
I want the Iroh QUIC/UDP socket to bind a pinned, configurable port via an optional `IROH_BIND_PORT` environment variable,
so that my per-user forwarded UDP port (e.g. `20000+ID` / `30000+ID` on the mikr.us model) maps to a stable QUIC port and peers can reach me with direct inbound QUIC instead of NAT hole punching or DERP relay fallback.

## Problem

`packages/backend/src/lib.rs` `create_app_with_state()` (around lines 267–276) builds the Iroh endpoint as `Endpoint::builder(presets::N0).hooks(auth_hook.clone()).bind()` with no bind address. iroh `1.0.0-rc.0` (pinned in `packages/backend/Cargo.toml`) then binds wildcard sockets `0.0.0.0:0` and `[::]:0` with ephemeral ports (the builder comes pre-configured with an IPv4 socket on `0.0.0.0` and an IPv6 socket on `[::]`, both port `0`), so the QUIC/UDP port changes on every restart.

On a VPS with shared IPv4 and static port forwarding (mikr.us model: ~300 hosts per public IPv4, per-user forwarded ports `20000+ID` and `30000+ID` that speak TCP+UDP, plus 5 extra TCP-only ports) an ephemeral UDP port cannot be forwarded. Inbound direct QUIC is therefore impossible, and traffic degrades to NAT hole punching or DERP relay fallback.

## Desired Outcome

- A new optional env var `IROH_BIND_PORT` (u16) pins the QUIC/UDP socket port while keeping dual-stack wildcard binding.
- When set and valid: the endpoint binds IPv4 `0.0.0.0:<port>` (required) and IPv6 `[::]:<port>` (best-effort — must not fail startup on IPv6-less hosts), implemented via iroh builder calls `clear_ip_transports()`, then `bind_addr(SocketAddr::from((Ipv4Addr::UNSPECIFIED, port)))`, then `bind_addr_with_opts(SocketAddr::from((Ipv6Addr::UNSPECIFIED, port)), BindOpts::default().set_is_required(false))`.
- When unset or invalid (non-numeric or out of range): behavior is exactly today's (ephemeral wildcard ports). Invalid values silently fall back to the default, matching the `env_parse` convention documented in `packages/backend/src/config.rs`.
- Startup logs the effective bind with `tracing::info` for ops observability.
- If the pinned port is already in use, startup FAILS loudly (iroh `BindError` propagated through `anyhow`) rather than silently picking another port.

## Migration Plan

1. Factor endpoint construction out of `create_app_with_state()` into a small `build_endpoint` helper in `packages/backend/src/lib.rs`, plus a parsing helper for the env var (`IROH_BIND_PORT` → `Option<u16>`, `env_parse`-style silent fallback).
2. When the parsed port is `Some`, build the endpoint with `clear_ip_transports()` + required IPv4 bind on `0.0.0.0:<port>` + best-effort IPv6 bind on `[::]:<port>`; when `None`, keep `Endpoint::builder(presets::N0)` default wildcard ephemeral binding unchanged.
3. Log the effective bind at startup (`tracing::info`); propagate a bind failure (port in use) through `anyhow` so startup fails fast.
4. Document `IROH_BIND_PORT` where `IROH_DATA_DIR` is documented: the root `README.md` backend env-var table and `packages/backend/README.md`.
5. No data migration, no feature flag: the env var is opt-in and the default path is byte-for-byte today's behavior.

## Verification

- Unit tests for the env parsing helper: valid value, missing value, non-numeric, out-of-range.
- One integration test in `packages/backend/tests/`: with `IROH_BIND_PORT` set to a free port, after `create_app_with_state` the endpoint's `bound_sockets()` (`Vec<SocketAddr>`) contains that port. (cargo-nextest runs one process per test, so env manipulation is safe.)
- Existing suites stay green: `pnpm test:backend` (cargo-nextest), `cargo clippy --tests -- -D warnings`, `cargo fmt --check`.
- Manual check: run the backend with `IROH_BIND_PORT` set to a forwarded port and confirm the log line reports the pinned bind.

## Risks

- **Pinned port already in use on the host** — mitigated by fail-fast: startup errors loudly instead of silently rebinding; the operator sees the `BindError` immediately.
- **IPv6-less hosts break on the IPv6 bind** — mitigated by the best-effort IPv6 bind (`BindOpts::default().set_is_required(false)`); only the IPv4 bind is required.
- **Invalid env values change behavior unexpectedly** — mitigated by the established `env_parse` silent-fallback convention (`packages/backend/src/config.rs`), keeping the unset/invalid path identical to today.
- **Docker/CI deployments pass a port the container does not expose** — UNMITIGATED here by design; container/CI deployment is Story 65's scope.
- **Port pinning without stable node identity still changes the node address on restart** (the NodeId derives from the secret key) — accepted; identity persistence is Story 64.

## Out of Scope

- Node identity persistence (Story 64).
- Container/CI deployment wiring (Story 65).
- Advertising external addresses (iroh `external_addr`).
- TLS/HTTP ports (`BACKEND_STATS_PORT` is unrelated and unchanged).

## Acceptance Criteria

- [x] Given `IROH_BIND_PORT` is unset, When the backend starts, Then the Iroh endpoint binds wildcard IPv4/IPv6 sockets with ephemeral ports exactly as today. (Default builder path preserved byte-for-byte; covered by the full existing suite.)
- [x] Given `IROH_BIND_PORT` is set to a free port N, When the backend starts, Then IPv4 binds `0.0.0.0:N` and `bound_sockets()` contains that port. (`iroh_bind_port.rs::pinned_bind_port_is_used_for_quic_sockets`.)
- [x] Given a host without IPv6, When `IROH_BIND_PORT` is set, Then startup succeeds with the IPv4 bind pinned and the IPv6 bind skipped (best-effort). (Implemented via `BindOpts::default().set_is_required(false)`; not exercised on a v6-less host — CI runners have IPv6.)
- [x] Given `IROH_BIND_PORT` is invalid (non-numeric or out of range), When the backend starts, Then the value silently falls back to default ephemeral wildcard binding. (`parse_bind_port_falls_back_to_ephemeral_default`; `0` behaves the same way.)
- [x] Given the pinned port is already in use, When the backend starts, Then startup fails loudly with the iroh `BindError` propagated through `anyhow` (no silent alternate port). (Propagated via `?` from `builder.bind()`; no automated test — port-collision tests are racy by nature.)
- [x] Given the backend starts with `IROH_BIND_PORT` set, When observing startup logs, Then a `tracing::info` line reports the effective bind (pinned port).
- [x] Given the documentation, When reading the backend env-var tables in root `README.md` and `packages/backend/README.md`, Then `IROH_BIND_PORT` is documented where `IROH_DATA_DIR` is documented.
- [x] Given the test suites, When `pnpm test:backend`, `cargo clippy --tests -- -D warnings`, and `cargo fmt --check` run, Then all stay green. (344 passed, 7 skipped; clippy/fmt clean.)
