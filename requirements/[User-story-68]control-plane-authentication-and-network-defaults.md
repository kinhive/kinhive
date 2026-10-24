# User Story 68: Control-Plane Authentication and Safer Network Defaults

## Status

- State: Implemented
- Readiness: Implemented and verified — admin bearer token on every `/api/*`
  route (SEC-001 fix), loopback default bind for the backend API and host
  firewall rules in the Ansible `base` role (ARCH-001 fix from
  kinhive-review-2026-10). Gates green: backend 369/369 (7 skipped), web
  130 unit + 5 integration, e2e `test_search_ui.spec.ts` 14/14,
  `cargo fmt`/`clippy --tests -D warnings`, `check:openapi:generated`,
  `check:spec-links`. The compose e2e specs need the docker-compose stack
  and run in CI's compose job.
- Related: `specs/operator-auth.md`, Story 65 (Ansible deployment), Story 63/64
  (endpoint runtime, node identity)

## Story

As a Kinhive operator running the stack on a public VPS,
I want the HTTP control plane to require an admin token, the backend API to bind
loopback by default, and the host firewall to be configured by the deployment
playbook,
so that only I can create shares, mint tickets, grant trust or revoke peers on my
node — even though the web UI port is reachable from the internet.

## Problem

All 32 `/api/*` routes — including mutating ones (`/api/shareCreate`,
`/api/invites/create`, `/api/tickets/revoke`, `/api/peers/grant`,
`/api/trust/grant`, `/api/admin/compact`) — are unauthenticated and the web
server proxies them verbatim on the publicly forwarded `WEB_PORT`. The backend
listener binds `0.0.0.0:BACKEND_STATS_PORT`, and `infra/roles/base` documents
"No firewall changes". Anyone who learns `host:WEB_PORT` gets full owner
authority: share any directory the process can read (including `/data/iroh` with
`secret.key`), issue tickets to themselves, revoke legitimate peers and grant
themselves trust.

## Desired Outcome

- Every `/api/*` route requires `Authorization: Bearer <admin token>`; a request
  without a valid credential gets `401` with `WWW-Authenticate: Bearer` and the
  shared `{"error": ...}` body. There are no anonymous HTTP routes (the container
  health probe is TCP-level and needs none).
- The token is an opaque 256-bit value generated at first boot into
  `<IROH_DATA_DIR>/admin.token` (mode `0600`, next to `secret.key`), stable across
  restarts, overridable via `BACKEND_ADMIN_TOKEN` (never persisted).
- Token comparison is constant-time; the OpenAPI document declares the bearer
  scheme for all operations.
- The web UI prompts for the token (gate when none is stored), sends it on every
  API call, and returns to the gate when the backend answers `401`.
- The backend HTTP listener binds `127.0.0.1:BACKEND_STATS_PORT` by default;
  `BACKEND_STATS_HOST` selects the interface explicitly (e.g. `0.0.0.0` inside a
  container network).
- The Ansible `base` role installs `ufw` and enables it with explicit allows for
  SSH (`kinhive_ssh_port`), the web port (TCP) and the Iroh QUIC port (UDP);
  `kinhive_firewall_enabled: false` skips it for hosts with an external
  firewall.
- The trust boundary is documented in `specs/operator-auth.md` and referenced
  from the deployment docs and READMEs.

## Migration Plan

1. Backend: `admin_token` module (load/generate + bearer middleware) wired around
   the whole router in `create_app_from_endpoint`; bind host resolved in `run()`.
2. Web: `adminToken` utility + token gate component; the REST client attaches the
   bearer header and drops the token on `401`.
3. Tests: `tests/api_admin_auth.rs` for the gate, unit tests for token handling
   and bind-host resolution; test harness injects credentials so existing suites
   keep their call sites.
4. E2E: spawned backends get `BACKEND_ADMIN_TOKEN`; Playwright seeds
   `localStorage` and attaches the header to raw API calls.
5. Deploy: `ufw` in the Ansible `base` role; compose files and docs updated
   (`docker-compose.yml` bridges opt into `0.0.0.0` explicitly).
6. No data migration: the token file is created on first boot of the upgraded
   backend; existing clients see the token gate once.

## Verification

- `packages/backend/tests/api_admin_auth.rs`: missing/wrong/non-bearer
  credentials → 401; valid token → 200; mutating and read routes equally gated;
  injection helper never overrides explicit credentials.
- Unit tests: token persistence/permissions/override/rotation source,
  constant-time comparison, bind-host default and override.
- Web unit tests: token utility lifecycle, bearer header attachment, `401`
  handling.
- Full gates: `cargo fmt --check`, `cargo clippy --tests -D warnings`,
  `pnpm test:backend`, `pnpm lint`, `pnpm test:frontend`, `pnpm check:spec-links`,
  `pnpm check:openapi:generated`.
- Manual smoke: start the backend, `curl /api/nodeInfo` → 401 without the token,
  200 with it.

## Risks

- **Operators locked out of their own UI** — mitigated: the token gate names the
  file to read, and the deployment doc shows the `docker exec` command.
- **Wrong `kinhive_ssh_port` locks out SSH on first firewall run** — mitigated:
  SSH is allowed before `ufw enable`, the role documents the check, and
  `kinhive_firewall_enabled: false` is the escape hatch. Residual risk stays
  with the operator's inventory.
- **Token is bearer-equivalent on plain HTTP** — documented as an operator
  responsibility (TLS/VPN); unchanged by this story.
- **Compose bridge deployments break on the loopback default** — mitigated:
  `docker-compose.yml` sets `BACKEND_STATS_HOST: 0.0.0.0` explicitly for its
  bridge-networked backends.

## Out of Scope

- TLS termination inside the stack (operator's reverse proxy / mikr.us
  subdomains).
- Per-user identities, sessions, or fine-grained roles — one operator token only.
- mTLS between web proxy and backend.
- CSRF `Origin` hardening beyond the auth gate.

## Acceptance Criteria

- [x] A request to any `/api/*` route without `Authorization: Bearer <token>`
      receives `401` with `WWW-Authenticate: Bearer` and the `ErrorResponse` body.
- [x] The valid token authenticates both read and mutating routes.
- [x] The token is generated once into `<IROH_DATA_DIR>/admin.token` with mode
      `0600` and survives restarts; `BACKEND_ADMIN_TOKEN` overrides it without
      touching the file.
- [x] Token verification is constant-time and accepts only the Bearer scheme.
- [x] The OpenAPI document declares the `adminToken` security scheme for all
      operations and the generated artifacts are in sync.
- [x] The web UI gates on the token, sends it on API calls, and recovers from
      `401` by returning to the gate.
- [x] `BACKEND_STATS_HOST` defaults to `127.0.0.1`; the effective bind is logged
      at startup.
- [x] The Ansible `base` role enables `ufw` with SSH/web/QUIC allows and stays
      idempotent.
- [x] `specs/operator-auth.md` documents the trust boundary and is referenced
      from the deployment docs and READMEs.
- [x] All existing backend/web/e2e suites stay green — backend 369/369
      (7 skipped), web 130 unit + 5 integration, Playwright
      `test_search_ui.spec.ts` 14/14. The compose e2e specs need the
      docker-compose stack and run in CI's compose job.
