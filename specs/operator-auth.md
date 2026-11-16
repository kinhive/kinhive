# Operator Authentication Specification

Living specification for the HTTP control plane's trust boundary: how the owner console
(`/api/*`) is authenticated, where the credential lives, and how the network exposure is
configured. The P2P plane is out of scope — peer authorization is governed by
`specs/authorization.md`.

---

## Trust Boundary

- **OPAUTH-001 (MUST).** Every `/api/*` route is owner authority — creating shares over any
  mounted path, minting and revoking tickets, granting trust, revoking peers, enumerating
  mounts, and triggering compaction — and every route requires the node's admin token; there
  are no anonymous HTTP routes. Enforcing tests: `packages/backend/tests/api_admin_auth.rs`
  (`mutating_routes_require_the_token`, `every_route_is_gated_not_only_mutating_ones`). Health
  probing is TCP-level (`health-probe` opens a socket and never issues an HTTP request). <!-- invariant: OPAUTH-001 -->
- The web server is a transparent proxy: it forwards the client's `Authorization` header
  to the backend and does not hold any credential of its own. Static UI assets are public;
  data behind them is not.
- A request that reaches the backend directly (`BACKEND_STATS_PORT`) faces exactly the
  same gate as one proxied through the web server.

## Admin Token

- **OPAUTH-002 (MUST).** The token is an opaque 256-bit value (32 random bytes, lowercase
  hex) stored at `<IROH_DATA_DIR>/admin.token` with mode `0600`, next to the node identity
  key: generated on first boot, stable across restarts, scoped to its data dir, and a blank
  token file is regenerated instead of becoming a blank credential. Enforcing tests:
  `admin_token::tests` (`generated_tokens_are_unique_hex`, `load_or_create_admin_token_persists_token`,
  `load_or_create_admin_token_file_is_0600`, `empty_token_file_is_regenerated`,
  `token_is_scoped_to_its_data_dir`). Deleting the file mints a new token and invalidates
  every stored client credential (UNBOUND — no test covers the rotation path). <!-- invariant: OPAUTH-002 -->
- **OPAUTH-003 (MUST).** `BACKEND_ADMIN_TOKEN` overrides the file when set to a non-empty
  value, and the override is never written to disk. Enforcing test:
  `admin_token::tests::env_override_wins_over_file`. The
  override exists for automation (e.g. an Ansible-managed deployment) that must know the
  credential without reading the volume. <!-- invariant: OPAUTH-003 -->
- The web UI keeps the token in `localStorage` under `kinhive.adminToken` and sends it
  as `Authorization: Bearer <token>` on every API call. When no token is stored, the UI
  shows a token gate instead of the console; when the backend answers `401`, the UI drops
  the stored token and returns to the gate with a one-shot notice that the token was
  rejected (`specs/web-infrastructure.md` § "Probe-First Auth Gate", WEBGATE-003).

## Token Verification

- **OPAUTH-004 (MUST).** Credentials travel as `Authorization: Bearer *** the scheme is
matched case-insensitively and the credential must be non-empty — any other scheme, a
missing header, or an empty credential is rejected. Enforcing tests:
`admin_token::tests::bearer_credential_requires_bearer_scheme`,
`packages/backend/tests/api_admin_auth.rs` (`request_without_token_is_rejected`,
`non_bearer_authorization_schemes_are_rejected`, `valid_token_is_accepted`). <!-- invariant: OPAUTH-004 -->
- **OPAUTH-005 (MUST).** Token comparison accepts exact matches only and is constant-time:
  verification never exits early on the first mismatching byte. Enforcing tests:
  `admin_token::tests::token_matches_exact_values_only` (exact-match semantics; the
  no-early-exit property is structural in `token_matches`),
  `packages/backend/tests/api_admin_auth.rs::wrong_token_is_rejected`. <!-- invariant: OPAUTH-005 -->
- **OPAUTH-006 (MUST).** Rejected requests receive `401 Unauthorized` with
  `WWW-Authenticate: Bearer realm="kinhive"` and the shared error body
  `{"error": "unauthorized"}` (`ErrorResponse` in the OpenAPI contract). Enforcing test:
  `packages/backend/tests/api_admin_auth.rs::unauthorized_body_matches_error_contract`. <!-- invariant: OPAUTH-006 -->
- The OpenAPI document declares the `adminToken` security scheme (HTTP bearer) as required
  for all operations.

## Network Binding

- **OPAUTH-007 (MUST).** `BACKEND_STATS_HOST` is a comma-separated list of bind addresses
  that defaults to `127.0.0.1,::1` (dual-stack loopback); a blank or missing value means the
  default, and explicit values are honoured as given. Enforcing tests:
  `packages/backend/src/startup.rs::tests` (`stats_bind_hosts_default_to_dual_loopback`,
  `stats_bind_hosts_honour_explicit_values`). The web proxy reaches the backend over
  loopback, and no other host can open a socket to the control plane. <!-- invariant: OPAUTH-007 -->
- Anything wider must be set explicitly and knowingly. Dual stack is the encouraged
  shape: `::` inside a container network serves both families from one socket (Linux
  dual-stack), or `0.0.0.0,::` where the platform separates the stacks
  (`net.ipv6.bindv6only=1`). IPv4-only values keep working but are discouraged.
- `BACKEND_STATS_PORT` defaults to `46815` when unset or blank; an invalid or `0` value fails startup with an error naming `BACKEND_STATS_PORT` rather than panicking (`packages/backend/src/startup.rs::tests::parse_stats_port_defaults_and_rejects_invalid_values`).

## Deployment Firewall

- The Ansible `base` role installs and configures `ufw`: default deny incoming, default
  allow outgoing, with explicit allows for SSH (`kinhive_ssh_port`), the web port
  (`kinhive_web_port`, TCP) and the Iroh QUIC port (`kinhive_iroh_udp_port`, UDP).
  `kinhive_firewall_enabled: false` skips the whole block for hosts that carry an
  external firewall.
- Firewall allows complement, but never replace, the token gate: a forwarded port that
  reaches `WEB_PORT` still lands on authenticated API routes.

## Limitations

- The admin token is bearer-equivalent to full owner authority over the node. On plain
  HTTP it is readable by anyone on the network path, so transport security (TLS-terminating
  reverse proxy, VPN) is the operator's responsibility; nothing in this design weakens or
  replaces it.
- There is no per-user identity or revocation list: rotating the token (delete
  `admin.token`, restart) is the recovery path for a leaked credential.
