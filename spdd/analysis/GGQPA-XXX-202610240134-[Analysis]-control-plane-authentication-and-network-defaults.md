# Analysis: Control-Plane Authentication and Safer Network Defaults

## Business Input

Security review `kinhive-review-2026-10` (`sections/standards-security.md`
SEC-001, `sections/architecture.md` ARCH-001, both critical): the entire HTTP
control plane is unauthenticated and publicly exposed through the web proxy; the
backend binds `0.0.0.0`; the Ansible playbook installs no firewall. Fix
directions: token (or mTLS) auth for the control plane, loopback default bind,
firewall rules in the base Ansible role.

## Linked Work Items

- User Story 68 — Control-Plane Authentication and Safer Network Defaults
- SEC-001 / ARCH-001 (kinhive-review-2026-10)

## Project Fingerprint

- Rust backend (axum 0.8 + Iroh) with a single `Router` built in
  `create_app_from_endpoint`; `AppState` is constructed literally in several
  integration tests, so widening it has a large blast radius.
- TypeScript web (Ripple/TSRX) with a hand-rolled `node:http` proxy
  (`server.mts`) that forwards all request headers verbatim and a typed
  `api-rest.mts` client used by every data hook.
- SPDD + lefthook gates; OpenAPI generated from `utoipa` annotations and
  drift-checked in CI (`check:openapi:generated`).
- Ansible (`infra/`) deploys `docker-compose.prod.yml` to mikr.us VPSes with
  per-user port forwarding (`mikrus_id`).

## Relevant Codebase Surface

- `packages/backend/src/lib.rs` — router assembly, `run()` listener bind,
  `load_or_create_secret_key` (the persistence pattern to mirror).
- `packages/backend/src/handlers/*` — 32 routes incl. `/api/admin/compact`.
- `packages/web/src/server.mts` — `/api` proxy (header pass-through already
  sufficient), `packages/web/src/client/api-rest.mts` + `main.mts`.
- `packages/backend/tests/common/support.rs` — `TestNode`/`with_app*` harness
  used by ~196 request call sites.
- `tests/e2e/*` — Playwright specs spawning real backends/web proxies; vitest
  backend E2E hitting real HTTP.
- `infra/roles/base`, `docs/10-deployment.md`, `docker-compose*.yml`.

## Domain Concepts

### Reuse

- `load_or_create_secret_key` atomic `0600` write pattern (`secret.key`) for the
  token file.
- The existing `ErrorResponse` JSON wire shape for the `401` body.
- `utoipa` modifiers for the OpenAPI security scheme.

### Extend

- `create_app_from_endpoint` gains one outermost layer; `TestNode` gains a raw
  router alongside the credential-injecting one.
- `server.mts` proxy needs no change (it already forwards `Authorization`).

### Introduce

- `admin_token` module (token lifecycle + bearer middleware),
  `BACKEND_STATS_HOST` bind configuration, `adminToken` web utility + token gate
  component, `specs/operator-auth.md`, `ufw` block in the Ansible `base` role.

### Business Rules

- Every `/api/*` route is owner authority → one token gates all of them; no
  anonymous HTTP routes (health probing is TCP-level).
- The token is bearer-equivalent to the node owner: generation at first boot,
  `0600`, rotation by deletion.
- Binding wider than loopback is always an explicit opt-in.

## Strategic Approach

### Candidates

1. **Backend bearer-token middleware + loopback default + ufw** (chosen): one
   opaque admin token generated next to `secret.key`; the web proxy stays
   transparent and the UI stores/sends the token.
2. **Authenticating reverse proxy (HTTP Basic in `server.mts`) + service token
   injection**: no UI work, but the web tier becomes the credential store and
   direct backend access is unprotected unless the backend also enforces a token
   — i.e. candidate 1's machinery plus a second credential.
3. **mTLS between proxy and backend**: strongest transport story, but no client
   certificate story for the browser UI and disproportionate PKI overhead for a
   single-operator node.

### Recommendation

Candidate 1, with the pieces of 2 that cost nothing (transparent Authorization
pass-through) and the deployment-side firewall of the report's recommendation.

### Rationale

- The report's minimum asks for exactly this shape; it protects both the proxied
  path and direct `BACKEND_STATS_PORT` access with one mechanism.
- Keeping the token in `AppState` was rejected: `AppState` is constructed
  literally in several test binaries, and the middleware can carry the token via
  `from_fn_with_state` instead.
- Applying auth inside `create_app*` (not only `run()`) makes the secure wiring
  the default for every embedder; tests inject credentials through a test-only
  outer layer that never overrides explicit headers.

## Risks & Gaps

### Technical Risks

- Test blast radius: ~196 request call sites — mitigated by the injection layer
  (call sites unchanged) plus a raw router for negative tests.
- OpenAPI drift when the security scheme lands — regenerated via
  `pnpm generate:openapi` and re-verified with `check:openapi:generated`.
- Compose bridge networks break on a loopback bind — `docker-compose.yml` opts
  into `0.0.0.0` explicitly.

### Product Risks

- Operators must enter the token once per browser; a rotated token bounces the
  UI back to the gate (deliberate, documented).
- A wrong `kinhive_ssh_port` in the inventory locks out SSH on first firewall
  run — documented, with `kinhive_firewall_enabled: false` as the escape.

### Knowledge Gaps

- None material: the mikr.us port-forward model (per-user `mikrus_id` ports) is
  already documented in `docs/10-deployment.md`.

### Open Questions

- RESOLVED — Which routes stay anonymous? None; the health probe is TCP-level
  (`health-probe` binary), so no HTTP route needs to be exempt.
- RESOLVED — Where does the token live? `<IROH_DATA_DIR>/admin.token`, mirroring
  `secret.key`; `BACKEND_ADMIN_TOKEN` overrides for automation.
- RESOLVED — Bearer token or mTLS? Bearer token (report's minimum; mTLS has no
  browser story). TLS stays an operator concern.
- RESOLVED — How do existing tests keep working? A test-only outer layer injects
  the node's token when the request carries no `Authorization`; negative tests
  use the raw router.

## Ready-for-Canvas Checklist

- [x] All touched modules identified (backend router/bind, web client/gate,
      test harness, e2e, compose, Ansible, docs, specs).
- [x] Open questions answered.
- [x] Contract changes pinned (`BACKEND_STATS_HOST`, `BACKEND_ADMIN_TOKEN`,
      `admin.token`, `kinhive_*` firewall vars, `adminToken` security scheme).
