# Operator Authentication Specification

Living specification for the HTTP control plane's trust boundary: how the owner console
(`/api/*`) is authenticated, where the credential lives, and how the network exposure is
configured. The P2P plane is out of scope — peer authorization is governed by
`specs/authorization.md`.

---

## Trust Boundary

- Every `/api/*` route is owner authority: creating shares over any mounted path, minting
  and revoking tickets, granting trust, revoking peers, enumerating mounts, and triggering
  compaction. All of it is gated by one rule: the caller must present the node's admin
  token. There are no anonymous HTTP routes — health probing is TCP-level
  (`health-probe` opens a socket and never issues an HTTP request).
- The web server is a transparent proxy: it forwards the client's `Authorization` header
  to the backend and does not hold any credential of its own. Static UI assets are public;
  data behind them is not.
- A request that reaches the backend directly (`BACKEND_STATS_PORT`) faces exactly the
  same gate as one proxied through the web server.

## Admin Token

- The token is an opaque 256-bit value (32 random bytes, lowercase hex) stored at
  `<IROH_DATA_DIR>/admin.token` with mode `0600`, next to the node identity key. It is
  generated on first boot and stable across restarts; deleting the file mints a new token
  and invalidates every stored client credential.
- `BACKEND_ADMIN_TOKEN` overrides the file when set to a non-empty value. The override is
  never written to disk — it exists for automation (e.g. an Ansible-managed deployment)
  that must know the credential without reading the volume.
- The web UI keeps the token in `localStorage` under `kinhive.adminToken` and sends it
  as `Authorization: Bearer <token>` on every API call. When no token is stored, the UI
  shows a token gate instead of the console; when the backend answers `401`, the UI drops
  the stored token and returns to the gate.

## Token Verification

- Credentials travel as `Authorization: Bearer <token>`; the scheme is matched
  case-insensitively and the credential must be non-empty. Any other scheme, a missing
  header, or an empty credential is rejected.
- Token comparison is constant-time: verification never exits early on the first
  mismatching byte.
- Rejected requests receive `401 Unauthorized` with `WWW-Authenticate: Bearer
realm="kinhive"` and the shared error body `{"error": "unauthorized"}`
  (`ErrorResponse` in the OpenAPI contract).
- The OpenAPI document declares the `adminToken` security scheme (HTTP bearer) as required
  for all operations.

## Network Binding

- `BACKEND_STATS_HOST` is a comma-separated list of bind addresses and defaults to
  `127.0.0.1,::1` (dual-stack loopback): the web proxy reaches the backend over loopback,
  and no other host can open a socket to the control plane. A blank or missing value
  means the default.
- Anything wider must be set explicitly and knowingly. Dual stack is the encouraged
  shape: `::` inside a container network serves both families from one socket (Linux
  dual-stack), or `0.0.0.0,::` where the platform separates the stacks
  (`net.ipv6.bindv6only=1`). IPv4-only values keep working but are discouraged.
- `BACKEND_STATS_PORT` (default `46815`) is unchanged.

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
