# REASONS Canvas: Iroh UDP Bind Port Pinning

## Linked Work Items

- No GitHub issue — GGQPA-XXX placeholder
- User Story 63 — Pin Iroh QUIC/UDP Bind Port (IROH_BIND_PORT)

## R — Requirements

### Goal

Pin the Iroh QUIC/UDP socket to a fixed, operator-chosen port via an optional `IROH_BIND_PORT` env var so static per-user UDP port forwarding on shared-IPv4 VPS hosts enables direct inbound QUIC.

### In Scope

- Optional `IROH_BIND_PORT` (u16) env var with `env_parse`-style silent fallback.
- Pinned dual-stack wildcard bind: IPv4 `0.0.0.0:<port>` required, IPv6 `[::]:<port>` best-effort.
- `build_endpoint` helper factored out of `create_app_with_state()` in `packages/backend/src/lib.rs`, plus an env parse helper.
- Startup `tracing::info` line reporting the effective bind.
- Fail-fast startup on port conflict (iroh `BindError` via `anyhow`).
- `IROH_BIND_PORT` documented where `IROH_DATA_DIR` is documented (root `README.md`, `packages/backend/README.md`).
- Unit tests for the parse helper; one integration test for the pinned bind.

### Out of Scope

- Node identity persistence (Story 64).
- Container/CI deployment wiring (Story 65).
- Advertising external addresses (iroh `external_addr`).
- TLS/HTTP ports (`BACKEND_STATS_PORT` unchanged).

### Acceptance Criteria

- [ ] Given `IROH_BIND_PORT` is unset, When the backend starts, Then the Iroh endpoint binds wildcard IPv4/IPv6 sockets with ephemeral ports exactly as today.
- [ ] Given `IROH_BIND_PORT` is set to a free port N, When the backend starts, Then IPv4 binds `0.0.0.0:N` and `bound_sockets()` contains that port.
- [ ] Given a host without IPv6, When `IROH_BIND_PORT` is set, Then startup succeeds with the IPv4 bind pinned and the IPv6 bind skipped (best-effort).
- [ ] Given `IROH_BIND_PORT` is invalid (non-numeric or out of range), When the backend starts, Then the value silently falls back to default ephemeral wildcard binding.
- [ ] Given the pinned port is already in use, When the backend starts, Then startup fails loudly with the iroh `BindError` propagated through `anyhow` (no silent alternate port).
- [ ] Given the backend starts with `IROH_BIND_PORT` set, When observing startup logs, Then a `tracing::info` line reports the effective bind (pinned port).
- [ ] Given the documentation, When reading the backend env-var tables in root `README.md` and `packages/backend/README.md`, Then `IROH_BIND_PORT` is documented where `IROH_DATA_DIR` is documented.
- [ ] Given the test suites, When `pnpm test:backend`, `cargo clippy --tests -- -D warnings`, and `cargo fmt --check` run, Then all stay green.

### Non-functional Requirements

- Performance: no behavior change when `IROH_BIND_PORT` is unset; startup overhead negligible (one env parse + one bind call).
- Security: no new network exposure — pinning only fixes the port of already-existing QUIC sockets; auth posture (`AuthHook`, `IROH_PEER_WHITELIST`) unchanged.
- Observability: one `tracing::info` startup line with the effective bind (pinned port or ephemeral default).

## E — Entities

```mermaid
classDiagram
    class BindPortSetting {
      +Option~u16~ PinnedPort
      +resolve_from_env() BindPortSetting
    }
    class EndpointBuilder {
      +build(auth_hook) Endpoint
    }
    class IrohEndpoint {
      +bound_sockets() Vec~SocketAddr~
    }
    BindPortSetting "1" --> EndpointBuilder : consumed by
    EndpointBuilder "1" --> IrohEndpoint : produces
```

- **BindPortSetting** (value object; represented by the parse helper's `Option<u16>`)
  - Purpose: the resolved `IROH_BIND_PORT` value — `Some(port)` when set and valid, `None` otherwise.
  - Key invariants: `None` on missing/invalid input (silent fallback, never an error); a `Some` value is always a pin-worthy port (`1..=65535`); `0` is filtered to `None` — treated as "not pinned" (see Consistency Findings).
  - Lifecycle states: resolved once at endpoint construction; immutable afterwards.
  - Ownership: `packages/backend/src/lib.rs` (parse helper beside `build_endpoint`).
- **IrohEndpoint** (existing external entity — read-only reference)
  - Purpose: the QUIC/UDP transport endpoint; `bound_sockets()` (public, `Vec<SocketAddr>`) exposes the bound addresses for verification.
  - Key invariants: exactly one IPv4 socket; one IPv6 socket when the host supports it.
  - Lifecycle states: built at app startup, closed via `ServerHandles::close()`.
  - Ownership: iroh `1.0.0-rc.0` crate; held in `ServerHandles.endpoint` (`packages/backend/src/lib.rs`).
- **EndpointBuilder / bind policy** (the new `build_endpoint` helper)
  - Purpose: the single place that decides pinned vs ephemeral binding and constructs the endpoint.
  - Key invariants: pinned path requires IPv4 bind and treats IPv6 as best-effort; unpinned path is byte-for-byte today's `Endpoint::builder(presets::N0)` behavior.
  - Ownership: `packages/backend/src/lib.rs`.

## A — Approach

### Chosen Strategy

Factor endpoint construction out of `create_app_with_state()` into `build_endpoint(auth_hook)` in `packages/backend/src/lib.rs`. A parse helper resolves `IROH_BIND_PORT` → `Option<u16>` using the `env_parse` silent-fallback convention from `packages/backend/src/config.rs`. When `Some(port)`: call `clear_ip_transports()` on the iroh builder, then `bind_addr(SocketAddr::from((Ipv4Addr::UNSPECIFIED, port)))` (required), then `bind_addr_with_opts(SocketAddr::from((Ipv6Addr::UNSPECIFIED, port)), BindOpts::default().set_is_required(false))` (best-effort IPv6). When `None`: keep `Endpoint::builder(presets::N0).hooks(auth_hook).bind()` unchanged (wildcard `0.0.0.0:0` + `[::]:0`, ephemeral). Log the effective bind with `tracing::info`. A bind failure (port in use) propagates the iroh `BindError` through `anyhow` — startup fails loudly, never rebinds silently.

### Rejected Alternatives

- **Extend `AppConfig` with an `iroh_bind_port` field** — the endpoint is built before `AppConfig::from_env()` runs in the current flow, forcing a config-read reorder or a duplicate parse for one parameter.
- **Retry/fallback across candidate ports on conflict** — violates the fail-fast rule; a silently different port cannot be forwarded and misleads operators.
- **Persisting the bind port in the data dir / SQLite** — configuration belongs to the deployment, not node state; env vars are the established mechanism (`IROH_DATA_DIR`, `IROH_PEER_WHITELIST`).

### Migration / Rollout

None — opt-in env var; the unset path is byte-for-byte today's behavior. No feature flag, no data migration, no API contract change. Operators adopt by setting `IROH_BIND_PORT` to their forwarded UDP port and restarting.

## S — Structure

### Module / Package Layout

- `packages/backend/src/lib.rs` — app factory + endpoint construction (the change's core module).
- `packages/backend/tests/` — integration tests (nextest, one process per test).
- `packages/backend/src/config.rs` — read-only reference for the `env_parse` convention.

### New Files

- `packages/backend/tests/iroh_bind_port.rs` — integration test asserting the pinned port appears in `bound_sockets()`.
- `specs/endpoint-runtime.md` — living specification; new section `§ "UDP Bind Port Pinning"` is the `Spec:` link target for the new unit and integration tests.

### Modified Files

- `packages/backend/src/lib.rs` — extract `build_endpoint` + `parse helper for IROH_BIND_PORT`; pinned-bind builder path; `tracing::info` bind log; unit tests for the parse helper in the in-source `#[cfg(test)]` module.
- `README.md` — add `IROH_BIND_PORT` row to the backend env-var table (next to `IROH_DATA_DIR`, ≈line 177).
- `packages/backend/README.md` — mention `IROH_BIND_PORT` alongside the `IROH_DATA_DIR` usage example (line 21).

### External Contracts

- New optional env var `IROH_BIND_PORT` (u16) — configuration surface only; no API endpoints, message schemas, or DB tables added or changed.

## O — Operations

```rust
// packages/backend/src/lib.rs
fn iroh_bind_port_from_env() -> Option<u16>
```

- Preconditions: none (reads process env).
- Postconditions: `Some(port)` iff `IROH_BIND_PORT` parses as `u16`; `None` on missing or invalid (non-numeric/out-of-range) input — silent fallback, never an error.
- Side effects: none.
- Error modes: none (invalid input falls back per the `env_parse` convention, `packages/backend/src/config.rs`).

```rust
// packages/backend/src/lib.rs
async fn build_endpoint(auth_hook: AuthHook) -> anyhow::Result<Endpoint>
```

- Preconditions: `auth_hook` constructed (as done today in `create_app_with_state`).
- Postconditions: endpoint bound per the resolved setting — pinned: IPv4 `0.0.0.0:<port>` required + IPv6 `[::]:<port>` best-effort (`clear_ip_transports()`, `bind_addr`, `bind_addr_with_opts(..., BindOpts::default().set_is_required(false))`); unpinned: wildcard `0.0.0.0:0` + `[::]:0` exactly as today. Effective bind logged via `tracing::info`.
- Side effects: binds UDP sockets; emits one `tracing::info` line.
- Error modes: iroh `BindError` (pinned port in use, or required IPv4 bind failure) propagated through `anyhow` → startup fails.

```rust
// packages/backend/src/lib.rs (modified)
pub async fn create_app_with_state(
    data_dir: PathBuf,
    auth_hook: AuthHook,
) -> anyhow::Result<(Router, ServerHandles, Arc<AppState>)>
```

- Preconditions: unchanged.
- Postconditions: unchanged except endpoint construction delegates to `build_endpoint(auth_hook)` (call site today ≈ lines 267–276).
- Side effects / error modes: as today, plus `build_endpoint` error modes above.

Call sequence (startup):

```mermaid
sequenceDiagram
    participant M as main.rs
    participant A as create_app_with_state
    participant B as build_endpoint
    participant I as iroh Endpoint
    M->>A: create_app(data_dir, auth_hook)
    A->>B: build_endpoint(auth_hook)
    B->>B: iroh_bind_port_from_env()
    alt IROH_BIND_PORT = Some(port)
        B->>I: clear_ip_transports() + bind_addr(0.0.0.0:port) + bind_addr_with_opts([::]:port, not required)
    else None
        B->>I: builder(presets::N0).bind() (wildcard, ephemeral)
    end
    I-->>B: Endpoint or BindError
    B-->>A: Endpoint (BindError → anyhow, startup aborts)
    A->>A: rest of app wiring (unchanged)
```

## N — Norms

- **Env-var naming `{MODULE}_{PARAMETER}` with `IROH_` prefix** — established by `IROH_DATA_DIR` / `IROH_PEER_WHITELIST` (`packages/backend/src/main.rs`, `README.md` env table) and User Story 27 ("Configurable Backend Tuning Parameters").
- **Silent fallback on missing/invalid env values** — `env_parse` convention documented in `packages/backend/src/config.rs`; apply the same for `IROH_BIND_PORT`.
- **Error handling: `anyhow::Result` propagation at startup** — established by `create_app*` in `packages/backend/src/lib.rs`; bind failures surface as `Err`, not panics.
- **Logging: structured `tracing::info`** — established startup logging pattern (User Story 31, structured-logging migration); the bind log is one structured line.
- **Testing** — unit tests in in-source `#[cfg(test)]` modules with an env-lock pattern (`packages/backend/src/config.rs` tests); integration tests in `packages/backend/tests/` run under cargo-nextest (one process per test → env manipulation safe); `/// Spec: specs/<file>.md § "<heading>"` doc-link above `#[test]` is required by the `check:spec-links` CI gate.

## S — Safeguards

### Unit Tests

- `packages/backend/src/lib.rs` (`#[cfg(test)]`) — parse helper behaviors: valid value → `Some(port)`; missing → `None`; non-numeric → `None`; `0` → `None` (not pinned, see Consistency Findings); out-of-range (`65536`, `99999`) → `None`; follow the `with_env_overrides` + env-lock pattern from `packages/backend/src/config.rs`.

### Integration / Contract Tests

- `packages/backend/tests/iroh_bind_port.rs` — Given a free port N chosen by the test, When `IROH_BIND_PORT=N` and `create_app_with_state` runs, Then `handles.endpoint.bound_sockets()` (public method returning `Vec<SocketAddr>`) contains `0.0.0.0:N` (and `[::]:N` when the host has IPv6). Safe env manipulation because cargo-nextest runs one process per test.
- Existing suites must stay green: `pnpm test:backend` (full nextest run), including `tests/common/` harness-based suites that build endpoints via `create_app_from_endpoint`.

### Static / Lint Rules

- `cargo clippy --manifest-path packages/backend/Cargo.toml --tests -- -D warnings`
- `cargo fmt --manifest-path packages/backend/Cargo.toml --all --check`
- CI `check:spec-links` (`pnpm test:ci`) — the new test file must carry a `/// Spec: specs/<section>.md § "<heading>"` doc link above `#[test]`; target section undecided (see Consistency Findings).

### Observability

- `tracing::info!` startup line: effective bind (pinned port vs ephemeral default), mirroring `config.log_effective()` style in `packages/backend/src/config.rs`.

### Rollback Plan

- Pure code revert (single PR); no data or schema changes. Operators simply unset `IROH_BIND_PORT` to return to today's ephemeral behavior without redeploying an older build.

## Consistency Findings

1. **Spec-link target (resolved at design time):** the `check:spec-links` CI gate needs a `/// Spec: specs/<section>.md § "<heading>"` line in `packages/backend/tests/iroh_bind_port.rs`, but `specs/` had no networking section. Decision: add a new living spec `specs/endpoint-runtime.md` with section `§ "UDP Bind Port Pinning"` (listed in Structure → New Files); the unit tests and the integration test both link to it.
2. **`IROH_BIND_PORT=0` semantics (resolved at design time):** `0` is treated as "not pinned" — the parse helper filters it to `None`, keeping the ephemeral-port default (same outcome as unset). A unit test locks this in, and the spec lists `0` alongside invalid values as a silent fallback.
3. All entities appear in Operations (BindPortSetting via `iroh_bind_port_from_env`, EndpointBuilder via `build_endpoint`, IrohEndpoint read-only via `bound_sockets()`); every new/modified file in Structure has an operation spec or is a pure docs change; every acceptance criterion maps to a test or check in Safeguards. No other contradictions between Approach and Operations.
