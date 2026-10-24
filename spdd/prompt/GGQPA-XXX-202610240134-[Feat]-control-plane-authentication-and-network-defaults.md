# REASONS Canvas: Control-Plane Authentication and Safer Network Defaults

## Linked Work Items

- User Story 68 — Control-Plane Authentication and Safer Network Defaults
- SEC-001 / ARCH-001 (kinhive-review-2026-10)
- Analysis: `spdd/analysis/GGQPA-XXX-202610240134-[Analysis]-control-plane-authentication-and-network-defaults.md`

## R — Requirements

### Goal

Only the node operator can drive the HTTP control plane: every `/api/*` route
requires an admin bearer token, the API listener defaults to loopback, and the
deployment playbook manages a host firewall.

### In Scope

- Bearer-token middleware for the whole axum router; token lifecycle
  (`admin.token` / `BACKEND_ADMIN_TOKEN`).
- `BACKEND_STATS_HOST` bind configuration (default `127.0.0.1`).
- Web UI token gate + bearer header + `401` recovery.
- OpenAPI `adminToken` security scheme + regenerated artifacts.
- Test-harness credential injection; auth integration tests; e2e token plumbing.
- `ufw` in the Ansible `base` role; compose/doc/spec updates.

### Out of Scope

- TLS termination, per-user identity/sessions/roles, mTLS, CSRF `Origin` checks.

### Acceptance Criteria

See User Story 68 § "Acceptance Criteria" (single source of truth).

### Non-functional Requirements

- Constant-time token comparison; token file `0600`.
- No regression in existing suites; ~196 test call sites keep their shape.
- Idempotent Ansible runs (second run reports no changes).

## E — Entities

| Entity                  | Shape                                                                                                                                   | Notes                                                   |
| ----------------------- | --------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------- |
| `admin_token` module    | `load_or_create_admin_token(Path) -> String`, `admin_auth_layer(Router, Arc<str>) -> Router`, `ADMIN_TOKEN_FILE`, `ADMIN_TOKEN_ENV`     | New, `packages/backend/src/admin_token.rs`              |
| Admin token value       | 32 random bytes → 64 lowercase hex chars                                                                                                | Mirrors `secret.key` persistence (atomic write, `0600`) |
| `stats_bind_host`       | `Option<String> -> String`                                                                                                              | `lib.rs`, default `127.0.0.1`                           |
| Web token utility       | `get/set/clearAdminToken`, `hasAdminToken`, `handleUnauthorized`                                                                        | `localStorage` key `kinhive.adminToken`              |
| `AdminTokenGate`        | Ripple component                                                                                                                        | Shown by `main.mts` when no token is stored             |
| `with_test_credentials` | `Router + Arc<str> -> Router`                                                                                                           | Test-only outer layer; never overrides explicit headers |
| `TestNode.app_unauthed` | `Router`                                                                                                                                | Raw production router for negative auth tests           |
| OpenAPI scheme          | `adminToken` (HTTP bearer, opaque)                                                                                                      | Global security requirement on all operations           |
| Ansible vars            | `kinhive_firewall_enabled`, `kinhive_ssh_port`, `kinhive_web_port`, `kinhive_iroh_udp_port`, `kinhive_extra_allow_rules` | `infra/roles/base/defaults/main.yml`                    |

## A — Approach

### Chosen Strategy

Outermost axum middleware (`from_fn_with_state`) around the fully assembled
router inside `create_app_from_endpoint`, so every embedder is gated by default.
The web proxy stays transparent (it already forwards `Authorization` verbatim);
the browser stores the token and sends it. Firewall policy is explicit-allow
(`ufw`) applied by the `base` role before `up -d`.

### Rejected Alternatives

- Token only in `run()`: embedders (and tests) would silently build unauthenticated
  routers.
- Credential in `AppState`: forces edits in every literal `AppState { .. }` test
  construction for no runtime benefit.
- HTTP Basic in the web proxy: adds a second credential and pushes the trust
  boundary into the proxy.

### Migration / Rollout

Upgrade → backend mints `admin.token` on first boot → operator reads it once and
enters it in the UI gate. Compose bridge stacks set `BACKEND_STATS_HOST:
0.0.0.0`; host stacks keep the loopback default. Ansible gains `ufw` on next
run; `kinhive_firewall_enabled: false` opts out.

## S — Structure

### Module / Package Layout

- `packages/backend/src/admin_token.rs` (new) — token lifecycle + middleware.
- `packages/backend/src/lib.rs` — module wiring, `stats_bind_host`, OpenAPI
  modifier.
- `packages/web/src/client/utils/adminToken.mts` (new),
  `components/AdminTokenGate.tsrx` (new), `api-rest.mts`, `main.mts`.
- `packages/backend/tests/api_admin_auth.rs` (new), `tests/common/support.rs`.
- `tests/e2e/*` — token env + headers + `localStorage` seeding.
- `infra/roles/base/{tasks,defaults}/main.yml`, `specs/operator-auth.md` (new),
  `specs/web-infrastructure.md`, `docs/10-deployment.md`, `README.md`,
  `packages/backend/README.md`, `infra/README.md`, `docker-compose*.yml`.

### New Files

- `packages/backend/src/admin_token.rs`
- `packages/backend/tests/api_admin_auth.rs`
- `packages/web/src/client/utils/adminToken.mts`
- `packages/web/src/client/utils/__tests__/adminToken.test.mts`
- `packages/web/src/client/components/AdminTokenGate.tsrx`
- `specs/operator-auth.md`

### Modified Files

- `packages/backend/src/lib.rs`, `packages/backend/tests/common/support.rs`
- `packages/web/src/client/api-rest.mts`, `api-rest.test.mts`, `main.mts`
- `tests/e2e/test_search_ui.helpers.ts`, `test_search_ui.spec.ts`,
  `test_search_ui.compose.spec.ts`, `test_backend_e2e.test.mts`
- `docker-compose.yml`, `docker-compose.prod.yml`
- `infra/roles/base/tasks/main.yml`, `infra/roles/base/defaults/main.yml`,
  `infra/README.md`, `docs/10-deployment.md`, `README.md`,
  `packages/backend/README.md`, `specs/web-infrastructure.md`

### External Contracts

- HTTP: `Authorization: Bearer <token>` on every `/api/*`; `401` +
  `WWW-Authenticate: Bearer realm="kinhive"` + `{"error":"unauthorized"}`.
- Env: `BACKEND_ADMIN_TOKEN` (override), `BACKEND_STATS_HOST` (bind,
  default `127.0.0.1`).
- Files: `<IROH_DATA_DIR>/admin.token` (`0600`).
- OpenAPI: `components.securitySchemes.adminToken`, global `security`.
- Ansible: `kinhive_*` firewall vars (ID-derived defaults).

## O — Operations

```bash
# read the operator credential on a deployed host
docker compose -f docker-compose.prod.yml exec backend cat /data/iroh/admin.token

# rotate: delete and restart (or pin BACKEND_ADMIN_TOKEN in .env)
docker compose -f docker-compose.prod.yml exec backend rm /data/iroh/admin.token
docker compose -f docker-compose.prod.yml restart backend

# manual API call
curl -H "Authorization: Bearer $(cat admin.token)" http://127.0.0.1:46815/api/nodeInfo

# firewall state on a host
ufw status verbose
```

## N — Norms

- `specs/operator-auth.md` is the living contract; `specs/web-infrastructure.md`
  cross-references it for proxy/client behaviour.
- Repo language is English (code, docs, commits); comments describe the present,
  never history.
- SPDD trailers on every commit; `Behavior-Changed: yes` (auth contract changed).

## S — Safeguards

### Unit Tests

- `admin_token.rs`: persistence, `0600`, env override, blank-file regeneration,
  uniqueness/format, constant-time comparison, Bearer parsing.
- `lib.rs`: `stats_bind_host` default/override.
- `adminToken.test.mts`: storage lifecycle, no-`localStorage` tolerance,
  `handleUnauthorized` clear + reload.

### Integration / Contract Tests

- `api_admin_auth.rs`: 401 for missing/wrong/non-bearer credentials on read and
  mutating routes, 200 with the token, gate on every route incl.
  `/api/openapi.json`, injection layer never overrides explicit headers, `401`
  body matches `ErrorResponse`.
- `api-rest.test.mts`: bearer header attachment, `401` → token dropped.

### Static / Lint Rules

- `cargo fmt --check`, `cargo clippy --tests -D warnings`, `pnpm lint`,
  `pnpm format:check`, `check:spec-links`, `check:openapi:generated`.

### Observability

- Startup log line carries the effective bind host/port; token generation is
  logged with its path (never the value).

### Rollback Plan

- Code: revert the commit; the `admin.token` file is inert once unused.
- Host: `kinhive_firewall_enabled: false` (or `ufw disable`) restores the
  previous network posture without touching data.

## Consistency Findings

- The review report's "bind `0.0.0.0`" evidence predates this change; the bind
  default is now documented in `specs/operator-auth.md` § "Network Binding" and
  the READMEs.
- `server.mts` needed no behavioral change: it already forwards all client
  headers, so the Authorization pass-through is asserted by the spec rather than
  by new code.
- Health probing needs no HTTP exemption: `health-probe` is a TCP connect.
