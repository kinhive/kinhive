# REASONS Canvas: Compose Bridge Network and Delegated Auth

## Linked Work Items

No GitHub issue — GGQPA-XXX placeholder

- User Story 69 — Compose Bridge Network with Delegated Auth

## R — Requirements

### Goal

Put the HTTP control plane behind a dedicated compose bridge network (only the web container can reach the backend API), delegate authentication to an external reverse proxy via a documented contract (no in-app user auth; optional bearer token as env-gated defense in depth), and ship firewall defaults in the Ansible base role — while the Iroh QUIC/UDP sync plane stays directly reachable from the internet.

### In Scope

- `docker-compose.prod.yml`: dedicated bridge network `kinhive-net` (`enable_ipv6: true`, fixed `ipam` v4/v6 subnets); `web` publishes `${WEB_PORT}/tcp` only; `backend` publishes `${IROH_BIND_PORT}/udp` only (no TCP published); backend API `BACKEND_STATS_PORT=46815` reachable only inside the compose network; web reaches it at `http://backend:46815` (`BACKEND_STATS_HOST: backend`).
- Explicit IPv6 trade-off documentation (bridge + IPv6 config vs host networking with loopback-bound API) in the compose file header and `docs/10-deployment.md`; live direct-vs-relay gate as rollout blocker.
- `docs/10-deployment.md` § new `## Delegated Auth (Reverse-Proxy Integration Contract)`: no user auth by default, backend trusts its network perimeter, nginx `auth_request` / traefik `ForwardAuth` pattern, header set/strip obligations, TLS + rate limiting at the proxy, LAN-only posture.
- Opt-in bearer mode: `BACKEND_API_TOKEN` env, default unset/empty = off; when set, `/api` routes require `Authorization: Bearer <token>` (401 otherwise), constant-time compare, never logged.
- `specs/deployment-security.md` (sections `§ "Network Perimeter"`, `§ "Delegated Auth Contract"`; the planned `Optional Bearer Token` section was dropped in favour of the shipped admin token — § Implementation Outcome).
- Ansible base role firewall defaults: inbound default-deny; allows only SSH `10000+mikrus_id`/tcp, web `30000+mikrus_id`/tcp, Iroh `20000+mikrus_id`/udp.

### Out of Scope

- In-app user/session auth (users, passwords, OAuth, login UI) — the app keeps zero user auth.
- TLS termination and rate limiting inside the stack (proxy responsibilities).
- `.github/workflows/ci.yml` and the compose e2e file `docker-compose.yml`.
- The P2P authorization model (`specs/authorization.md` — entitlements/trust), unchanged.
- VPS provisioning and monitoring.

### Acceptance Criteria

- [ ] Given `docker-compose.prod.yml`, When inspected, Then both services share bridge network `kinhive-net` with `enable_ipv6: true` + fixed `ipam` subnets and neither uses `network_mode: host`.
- [ ] Given the running stack, When host listeners are inspected, Then `WEB_PORT`/tcp and `IROH_BIND_PORT`/udp are listening and `BACKEND_STATS_PORT` has no host-level TCP listener.
- [ ] Given a container outside `kinhive-net`, When it tries the backend API, Then it is unreachable; given the `web` container, Then `http://backend:46815/api/nodeInfo` succeeds.
- [ ] Given the web service, When its config is read, Then `BACKEND_STATS_HOST` is `backend` and `/api` proxying (`packages/web/src/server.mts`) is behaviorally unchanged.
- [ ] Given the two hosts, When a share→invite→redeem transfer runs, Then direct QUIC dominates (iptables INPUT byte counters on `20000+mikrus_id`/udp vs relay traffic) — bridge networking must not push peers onto relays.
- [ ] Given `docs/10-deployment.md`, When read, Then `## Delegated Auth (Reverse-Proxy Integration Contract)` states no user auth by default + trust-the-perimeter, and documents the nginx/traefik forward-auth pattern and the LAN-only posture.
- [ ] Given the contract, When read, Then it lists proxy-set headers (`X-Forwarded-Proto`, `X-Forwarded-For`, `X-Forwarded-Host`, `X-Forwarded-User`) and proxy-stripped headers (`X-Forwarded-User`, `Remote-User`, `X-Auth-*`), noting the web proxy forwards headers verbatim.
- [ ] Given `BACKEND_API_TOKEN` unset/empty, When `/api` is called, Then no auth is required (default off).
- [ ] Given `BACKEND_API_TOKEN` set, When `/api` is called with no/wrong bearer, Then 401; with the correct bearer, Then the request passes; the token is compared in constant time and never logged.
- [ ] Given the new backend tests, When CI runs, Then `check:spec-links`, `cargo fmt --check`, `clippy --tests -- -D warnings`, `cargo nextest` all pass.
- [ ] Given `infra/roles/base/`, When it runs with `mikrus_id`, Then inbound is default-deny with exactly the three allows and the SSH rule precedes firewall enablement.
- [ ] Given a re-run of the base role, Then it reports no changes and SSH access survives.
- [ ] Given the deployment guide, When firewalls are read about, Then the ufw/Docker bypass is documented and compose `ports:` is named as the authoritative allow-list.
- [ ] Given the compose header comment, When read, Then the IPv6 trade-off is explicit (bridge needs IPv6 config or the direct-IPv6 QUIC path degrades to relays; fallback = host networking + loopback API).

### Non-functional Requirements

- Performance: no app-latency change expected; the sync plane must retain direct QUIC paths (gate: direct bytes dominate relay bytes).
- Security: HTTP control plane unreachable from the internet by topology; perimeter trust is explicit and documented; bearer mode is a backstop, not an auth system; no secrets in git (token lives in `.env` on the host).
- Observability: startup log notes whether bearer mode is on (without the token); relay-vs-direct regression visible via the existing live verification method (iptables counters) documented in the runbook.

## E — Entities

```mermaid
classDiagram
    class ComposeStack {
      +string compose_file
      +Network kinhive_net
    }
    class PerimeterNetwork {
      +string name
      +bool ipv6_enabled
      +string v4_subnet
      +string v6_subnet
    }
    class BackendService {
      +int api_port
      +int iroh_udp_port
      +string api_bind
    }
    class WebService {
      +int web_port
      +string backend_stats_host
    }
    class DelegatedAuthContract {
      +string set_headers
      +string strip_headers
      +string postures
    }
    class BearerTokenGuard {
      +string env_var
      +bool enabled_by_default
      +verify(Header)
    }
    class FirewallPolicy {
      +int ssh_port
      +int web_port
      +int iroh_udp_port
      +string default_deny
    }
    ComposeStack "1" *-- "1" PerimeterNetwork
    ComposeStack "1" *-- "1" BackendService
    ComposeStack "1" *-- "1" WebService
    BackendService "1" --> "0..1" BearerTokenGuard : guards api when enabled
    WebService ..> BackendService : proxies api over compose DNS
    DelegatedAuthContract ..> WebService : governs front-proxy posture
    FirewallPolicy ..> BackendService : host-level backstop
```

- **ComposeStack** — `docker-compose.prod.yml` as deployed. Purpose: the production topology. Invariant: exactly the two services and one shared bridge network. Ownership: repo root + `infra/roles/kinhive/` (installs it).
- **PerimeterNetwork** — the `kinhive-net` bridge (IPv6-enabled). Purpose: make "only web reaches the API" structural. Invariant: no published TCP port for `backend`. Lifecycle: created by `docker compose up`.
- **BackendService** — `backend` service; HTTP API on `BACKEND_STATS_PORT=46815` (binds `0.0.0.0` INSIDE the network, `packages/backend/src/lib.rs`) + Iroh QUIC on `IROH_BIND_PORT`/udp published to the host. Ownership: `packages/backend`.
- **WebService** — `web` service; publishes `WEB_PORT`, proxies `/api` to `http://backend:46815` with verbatim headers (`packages/web/src/server.mts`). Ownership: `packages/web`.
- **DelegatedAuthContract** — prose contract in `docs/10-deployment.md`. Purpose: outsourcable auth. Invariant: the app consumes none of the proxy headers.
- **BearerTokenGuard** — optional env-gated guard (`BACKEND_API_TOKEN`, default off). Purpose: defense in depth for `/api`. Lifecycle: `Off (env unset) | On (env set)`. Ownership: `packages/backend/src/lib.rs`.
- **FirewallPolicy** — base-role ufw config derived from `mikrus_id`. Invariant: default-deny inbound; exactly three allows. Ownership: `infra/roles/base/`.

## A — Approach

### Chosen Strategy

Rework `docker-compose.prod.yml` to a two-service bridge topology: define network `kinhive-net` (`enable_ipv6: true`, fixed `ipam` subnets v4 `172.30.0.0/24` / v6 ULA, both env-overridable), attach `backend` and `web`, publish only `${WEB_PORT}/tcp` (web) and `${IROH_BIND_PORT}/udp` (backend), and point the web at `BACKEND_STATS_HOST: backend`. The backend binary is unchanged except one additive, env-gated bearer layer on the `/api` router (`BACKEND_API_TOKEN`, default off) — everything else about "auth" is a documented proxy contract in `docs/10-deployment.md`. The Ansible base role gains idempotent ufw defaults (SSH/web/Iroh only). Rollout is data-gated: if the live direct-vs-relay measurement shows QUIC degrading under Docker NAT, fall back to host networking with the API bound to loopback (candidate 2 of the analysis) while keeping the auth and firewall deliverables.

### Rejected Alternatives

- **Host networking + loopback-only API as the primary** — simpler and zero QUIC risk, but "only the web container can reach the API" becomes "only local processes" (weaker perimeter, no isolation). Kept as the named fallback, not the default.
- **Host networking + firewall-only protection of `BACKEND_STATS_PORT`** — leaves the API exposed whenever the firewall drifts; ufw does not even filter Docker-published ports; no structural guarantee. Rejected as primary; firewall kept as backstop.
- **In-app auth stack (users/sessions/OAuth)** — explicitly against the owner's intent (minimize custom auth, delegate outward). Rejected outright.
- **A full reverse proxy inside the compose stack (nginx container)** — adds a service to a 1 GB-RAM host and bakes in one proxy choice; the contract lets operators pick nginx/traefik/Cloudflare/mikr.us's own HTTPS. Rejected.

### Migration / Rollout

No data migration (volume, images, env contract unchanged; `BACKEND_STATS_HOST` flips from `127.0.0.1` to `backend` inside the compose file). Steps: land compose + docs + bearer guard + firewall; run the Ansible playbook on both hosts; run the live gate (share→invite→redeem + iptables byte counters per family); on relay regression, switch to the fallback topology (documented as a one-file revert). Rollback: revert `docker-compose.prod.yml` to host networking (previous file restores everything; the bearer layer is inert when the env var is unset).

## S — Structure

### Module / Package Layout

- `packages/backend/src/` — backend crate; `lib.rs` owns endpoint/API construction (`iroh_bind_port_from_env`, `build_endpoint`, router assembly in `create_app_with_state`).
- `packages/backend/tests/` — integration tests, one binary per concern, `/// Spec:` link above every `#[test]`.
- `infra/` — Ansible project (roles base → docker → kinhive), consumed as-is by this change except the base role.

### New Files

- `specs/deployment-security.md` — sections `§ "Network Perimeter"`, `§ "Delegated Auth Contract"` (the planned `Optional Bearer Token` section was dropped — § Implementation Outcome); spec-link target for the new tests and the normative home of the proxy contract.
- `packages/backend/tests/api_bearer_token.rs` — bearer-mode behavior tests (superseded: not built; the shipped spec sections are `§ "Network Perimeter"` and `§ "Delegated Auth Contract"`).
- `infra/requirements.yml` — pins `community.general` (for `community.general.ufw`), installed on the operator host via `ansible-galaxy collection install -r infra/requirements.yml` (fallback if collections must stay out: idempotent `ansible.builtin.command: ufw …` tasks).

### Modified Files

- `docker-compose.prod.yml` — drop `network_mode: host`; add `kinhive-net` (`enable_ipv6: true`, `ipam`); backend publishes `${IROH_BIND_PORT}/udp` only; web publishes `${WEB_PORT}/tcp` only, `BACKEND_STATS_HOST: backend`; header comment rewritten (network isolation + IPv6 trade-off + fallback).
- `packages/backend/src/lib.rs` — add `api_bearer_token_from_env()` (next to `iroh_bind_port_from_env`) and the bearer layer on the `/api` routes of the `Router` (~line 577); unit tests inline `#[cfg(test)] mod tests` (pattern: `packages/backend/src/config.rs`).
- `docs/10-deployment.md` — new `## Delegated Auth (Reverse-Proxy Integration Contract)`; update `## Topology`, `## Port mapping`, `## Troubleshooting` (relay regression under bridge), note the ufw/Docker bypass.
- `infra/roles/base/tasks/main.yml` — replace the "No firewall changes" stance with idempotent ufw tasks (allow SSH first, then web/tcp, Iroh/udp, then default deny + enable).
- `infra/roles/base/defaults/main.yml` — add `kinhive_firewall_enabled: true` and firewall-related defaults.

### External Contracts

- Compose env: `BACKEND_STATS_HOST` semantics change (loopback → service name `backend`); `BACKEND_API_TOKEN` added (optional). `IROH_BIND_PORT`, `WEB_PORT`, `BACKEND_STATS_PORT` unchanged.
- HTTP: no endpoint shape changes. `/api` gains an optional `Authorization: Bearer` requirement (401 `WWW-Authenticate: Bearer` on failure) ONLY when `BACKEND_API_TOKEN` is set.
- Host sockets: `BACKEND_STATS_PORT` no longer bound on the host at all; `WEB_PORT`/tcp and `IROH_BIND_PORT`/udp remain.
- Docs: proxy header contract (`X-Forwarded-*` set/strip tables).

## O — Operations

### `api_bearer_token_from_env` — `packages/backend/src/lib.rs`

```rust
fn api_bearer_token_from_env() -> Option<String>
```

- Preconditions: none (reads `BACKEND_API_TOKEN`).
- Postconditions: `Some(token)` when the var is non-empty; `None` when unset/empty (default off).
- Side effects: none.
- Error modes: none — an empty value is treated as off (never a misconfiguration crash).

### Bearer layer (axum middleware on the `/api` routes) — `packages/backend/src/lib.rs`

```rust
fn bearer_auth_layer(token: String) -> impl Layer<...> // applied via Router::layer
async fn authorize_bearer(req: Request, next: Next, token: &str) -> Response
```

- Preconditions: layer is attached only when `api_bearer_token_from_env()` returns `Some`; header parse is tolerant (no header ⇒ deny).
- Postconditions: requests carrying `Authorization: Bearer <token>` (constant-time-equal) pass through unchanged; all others on `/api` return `401` with `WWW-Authenticate: Bearer` and an empty/JSON error body; non-`/api` routes unaffected.
- Side effects: one `tracing::info!("api bearer token auth enabled")` at startup — never logs the token.
- Error modes: malformed `Authorization` header ⇒ 401 (no panic, no partial match leaks).

### Compose topology (declarative; effective "operations")

```mermaid
sequenceDiagram
    participant Inet as Internet
    participant Host as VPS host
    participant Proxy as front proxy (optional)
    participant Web as web (bridge)
    participant BE as backend (bridge)
    Inet->>Host: TCP WEB_PORT (published)
    Host->>Web: DNAT to web
    Note over Web: proxy contract applies at the front proxy
    Web->>BE: GET api path over compose DNS (internal only)
    BE-->>Web: 200 / 401 (bearer layer if BACKEND_API_TOKEN set)
    Web-->>Inet: response
    Inet->>Host: UDP IROH_BIND_PORT (published, sync plane)
    Host->>BE: DNAT to Iroh QUIC socket
    Note over BE: direct QUIC (IPv4/IPv6) — gated live; relays = regression
```

- Invariants: no published TCP for `backend`; the API port has no host-level listener; only `web` can open `backend:46815` because only it joins `kinhive-net` besides `backend` itself.
- Error modes: a stray `ports:` entry for the API would break the perimeter — guarded by the acceptance check (`ss -tln` on the host) and code review.

### Ansible base-role firewall flow — `infra/roles/base/tasks/main.yml`

- Task order (idempotent ufw tasks, skipped when `kinhive_firewall_enabled: false`): (1) allow `{{ 10000 + mikrus_id }}/tcp` (SSH), (2) allow `{{ 30000 + mikrus_id }}/tcp` (web), (3) allow `{{ 20000 + mikrus_id }}/udp` (Iroh), (4) set incoming policy `deny`, (5) `ufw enable`.
- Preconditions: `mikrus_id` defined in the inventory (Story 66 contract); connection over the SSH allow port.
- Postconditions: inbound default-deny; exactly the three allows; re-run reports no changes.
- Side effects: host firewall state (ufw). Error modes: `ufw` absent on a non-Ubuntu image ⇒ task fails loudly (mitigation documented; mikr.us images are Ubuntu 24.04).

### `docs/10-deployment.md` contract section (prose deliverable)

- Contents: "the app performs no user authentication by default; the backend trusts its network perimeter"; postures (a) forward-auth proxy — nginx `auth_request` / traefik `ForwardAuth` snippet shapes, TLS termination, rate limiting; (b) LAN-only. Header tables: SET `X-Forwarded-Proto`, `X-Forwarded-For`, `X-Forwarded-Host`, `X-Forwarded-User`; STRIP from clients `X-Forwarded-User`, `Remote-User`, `X-Auth-*` (because `packages/web/src/server.mts` forwards `req.headers` verbatim). Bearer backstop paragraph (`BACKEND_API_TOKEN`, default off, defense in depth).

## N — Norms

- English-only artifacts; comments explain the present, never history (kinhive skill § Code conventions). The rewritten compose header comment states the CURRENT topology rationale, not the story of the old one.
- Error handling: env parsing follows the existing tolerant `*_from_env` helpers in `packages/backend/src/lib.rs` (`iroh_bind_port_from_env`, `parse_bind_port`); a missing/empty `BACKEND_API_TOKEN` is "off", never an error.
- Logging: `tracing` startup `info` lines (pattern: `config.log_effective()`, `run()`'s auth lines); the bearer-enabled line carries a boolean only.
- Testing: cargo-nextest; unit tests inline `#[cfg(test)] mod tests` (pattern `packages/backend/src/config.rs`); integration tests in `packages/backend/tests/` with `/// Spec: specs/<file>.md § "<heading>"` above every `#[test]` (CI gate `check:spec-links`); async env tests need no lock (nextest = process per test) but must not hold a lock across `.await` (`clippy::await_holding_lock`, `-D warnings`).
- Ansible: idempotent tasks, secrets out of git, `no_log: true` for anything secret (Story 66 conventions); port arithmetic from `mikrus_id` only.
- Formatting/lint: `cargo fmt --check`, `clippy --tests -- -D warnings`, `pnpm lint` / `format:check` for web-adjacent prose.

## S — Safeguards

### Unit Tests

Inline `#[cfg(test)] mod tests` in `packages/backend/src/lib.rs`:

- `api_bearer_token_from_env()` returns `None` when `BACKEND_API_TOKEN` is unset or empty, `Some` when set (pattern: `with_env_overrides` from `packages/backend/src/config.rs`).

### Integration / Contract Tests

`packages/backend/tests/api_bearer_token.rs` (superseded — not built; the shipped enforcement is `packages/web/src/deployment-topology.test.mts`):

- token unset ⇒ `/api/nodeInfo` 200 without any `Authorization` header (default-off guarantee);
- token set ⇒ no header 401, wrong token 401, correct `Authorization: Bearer` 200;
- non-`/api` routes unaffected when the token is set.

Topology/contract gates (runbook + Ansible, not CI — `ci.yml` untouched by standing rule):

- host `ss -tln` shows `WEB_PORT` and NOT `BACKEND_STATS_PORT`; `ss -uln` shows `IROH_BIND_PORT`;
- reachability probe from outside `kinhive-net` (fails) and from `web` (succeeds);
- live direct-QUIC gate on the two hosts (iptables INPUT byte counters, Story 66 method);
- `ansible-playbook --syntax-check`; second base-role run reports no changes; SSH survives.

### Static / Lint Rules

- `check:spec-links` for the new test file; `cargo fmt --check`; `clippy --tests -- -D warnings`; `cargo nextest` green.

### Observability

- Startup line "api bearer token auth enabled: true|false" (boolean only).
- Deployment guide keeps the direct-vs-relay verification method as the standing check after upgrades.

### Rollback Plan

- Topology: restore the previous `docker-compose.prod.yml` (host networking) — the API becomes reachable again per the old model; the fallback variant (host networking + loopback-bound API, one-line bind change) is documented and pre-decided for a failed QUIC gate.
- Bearer mode: unset `BACKEND_API_TOKEN` and `docker compose up -d` — the layer is inert when off; no data touched.
- Firewall: `kinhive_firewall_enabled: false` (or `ufw disable`) restores the pre-story state; the role is idempotent either way.

## Consistency Findings

- Every entity in **E** is exercised in **O** (or is declarative state owned there): `ComposeStack`/`PerimeterNetwork`/`BackendService`/`WebService` in the compose topology ops; `BearerTokenGuard` in `api_bearer_token_from_env` + the bearer layer; `FirewallPolicy` in the base-role task flow; `DelegatedAuthContract` in the docs deliverable (prose entity — no method surface by design).
- Every file in **S (Structure)** appears in **O**: `packages/backend/src/lib.rs` (helper + layer), `packages/backend/tests/api_bearer_token.rs` (Safeguards), `docker-compose.prod.yml`, `docs/10-deployment.md`, `infra/roles/base/*`, `infra/requirements.yml` (install step named in Migration/Rollout), `specs/deployment-security.md` (spec-link target).
- Every acceptance criterion in **R** maps to a Safeguard: topology + reachability ⇒ topology gates; QUIC directness ⇒ live gate; contract docs ⇒ runbook review check; bearer behavior ⇒ integration tests + unit test; CI gates ⇒ Static/Lint; firewall ⇒ Ansible checks (syntax, idempotence, SSH survival); IPv6 trade-off text ⇒ doc review check.
- **Open dependency (not a contradiction):** the direct-QUIC-under-bridge claim is unverified (Knowledge Gap in the analysis); the Canvas names the live gate as a rollout blocker and the host-network fallback as pre-decided, so the design does not assume the outcome.
- **Known trade-off, stated rather than hidden:** bridge networking + Docker IPv6 NAT is strictly more moving parts than host networking; it is chosen because the perimeter requirement is structural, and the sync-plane risk is bounded by measurement and a rollback.

## Implementation Outcome (reconciliation)

This Canvas is the pre-implementation record; what shipped differs in four places:

- **Bearer mode removed.** Every `/api/*` route already requires the mandatory admin token
  (`specs/operator-auth.md`), so `BACKEND_API_TOKEN`, `api_bearer_token_from_env`, the bearer
  layer, `packages/backend/tests/api_bearer_token.rs` and `§ "Optional Bearer Token"` were not
  built. The spec sections that shipped are `§ "Network Perimeter"`, `§ "Delegated Auth
Contract"`, `§ "Firewall Defaults"` and `§ "Live Direct-Path Gate"`.
- **Network name and publish knob.** The network ships as `kinhive-net` (product rename);
  `WEB_PUBLISH_HOST` (default `127.0.0.1`) is where the web port is published, and
  `WEB_HOST=0.0.0.0` is only the in-container bind.
- **Enforcement moved to the web test tree.** `packages/web/src/deployment-topology.test.mts`
  asserts the compose topology and the base-role firewall ordering; `packages/web/src/server.test.mts`
  asserts the verbatim header forwarding that motivates the proxy strip contract.
- **Firewall was already shipped** in `infra/roles/base`; this change adds the ufw/Docker-bypass
  statement to the guide and the ordering contract to the spec. The live direct-path gate stays
  deferred to the rollout: no host was deployed or restarted by this change.
