# Analysis: Owner-only web access to both mikr.us hosts (Story 72)

Scope: pick and shape the gate that lets only the owner reach the Kinhive web UI on
host-a / host-b. Grounded in repo state at `3958b54` and the Story 72 host recon.
Honesty markers: [verified] = read in code/infra or recorded recon; [unverified] = needs a
check on the host before/at implementation.

## 1. Ground truth (what the code and infra actually do today)

- Production stack: `docker-compose.prod.yml`, both services `network_mode: host` [verified].
  There is **no bridge network** yet; the Story 69 bridge is not implemented. Any design
  that assumes "Caddy on the bridge network" does not match the deployed topology.
- Web server: `packages/web/src/server.mts` calls `server.listen(webPort)` with **no host**,
  so Node binds all interfaces (`*:30000+ID`) [verified]. There is no `WEB_HOST` knob.
- Backend binds `127.0.0.1:BACKEND_STATS_PORT` (46815) by default [verified, compose comment +
  operator-auth spec]. It is not public.
- Web `/api/*` proxy forwards the client's headers verbatim, including `Authorization`
  (`headers: req.headers`) [verified]. `specs/operator-auth.md` § Trust Boundary codifies this.
- Backend gate: `admin_token.rs` accepts only `Authorization: Bearer <token>`, returns 401
  with `WWW-Authenticate: Bearer realm="kinhive"` [verified].
- Client: `main.mts` mounts `AdminTokenGate` unless `localStorage["kinhive.adminToken"]`
  is set; `api-rest.mts` sets `Authorization: Bearer <token>` explicitly on every call and on
  any 401 clears the token and reloads [verified].
- Ansible: roles `base` (tz, packages, ufw), `docker`, `kinhive` (compose + `.env` with
  `WEB_PORT = 30000 + mikrus_id`, IROH `20000 + mikrus_id`; post-deploy probe expects `401`
  on `/api/nodeInfo`) [verified]. Secrets read from `<private-secrets>/` on the operator
  host (pattern: `ghcr_pat_file`) [verified].
- TLS: mikr.us terminates HTTPS for `serwer-port.mikrus.cloud` and forwards to the host port
  over IPv6 [verified per wiki, story]. Owner chose `mikrus.cloud` + Option A (basic auth).

## 2. Options compared

| Option                                    | Stops non-owner how                 | Before app?                                                                                          | RAM (1 GiB host)                       | Ops / lockout                                                                 | Verdict                                         |
| ----------------------------------------- | ----------------------------------- | ---------------------------------------------------------------------------------------------------- | -------------------------------------- | ----------------------------------------------------------------------------- | ----------------------------------------------- |
| (a/e) Caddy + `basic_auth` (bcrypt)       | password challenge on every request | yes                                                                                                  | small, ~20-40 MB [unverified, measure] | 1 compose service + Caddyfile; break-glass = SSH tunnel                       | **Recommended** (owner already chose)           |
| (a) Caddy + mutual TLS                    | client cert                         | would be, but **impossible here**: mikr.us terminates TLS upstream, Caddy never sees the client cert | —                                      | —                                                                             | Rejected (topology)                             |
| (b) custom token/cookie gate              | login form + session cookie         | in-app or custom sidecar                                                                             | small                                  | new auth code to own and test                                                 | Rejected: violates auth-minimalization          |
| (c) SSH tunnel / Tailscale only           | no public port                      | yes                                                                                                  | tailscaled ~30-50 MB [unverified]      | needs client on every device                                                  | Keep SSH tunnel as **break-glass**, not primary |
| (d) extend Story-68 token to the UI shell | bearer on static assets             | in-app                                                                                               | 0                                      | token typed per browser; still served over plain HTTP if port is hit directly | Rejected: more app auth, no TLS guarantee       |

Mutual TLS is the one option that looks attractive on paper and is structurally unavailable:
TLS ends at mikr.us, so Caddy only sees plain HTTP.

## 3. Critical finding: Basic auth and the in-app Bearer header collide

Both mechanisms use the single `Authorization` header.

- With a token in `localStorage`, `api-rest.mts` sets `Authorization: Bearer ...` explicitly;
  an explicit header replaces the browser's cached Basic credentials. Caddy then sees no Basic
  credentials → 401 → client `handleUnauthorized()` clears the token and reloads → user lands
  on the token gate again. **Every API call fails; a reload loop follows.**
- Without a token, the browser attaches the cached Basic credentials to same-origin `fetch`
  [standard browser behaviour; verify in Chromium + Firefox], Caddy authenticates and can then
  **replace** `Authorization` with `Bearer <admin token>` toward the web upstream. The backend
  gate passes. But `main.mts` never gets there: it shows `AdminTokenGate` because
  `hasAdminToken()` is false.

So Story 72 AC3 ("API calls succeed without entering the admin token") **cannot be met by
infra alone**. A small client change is required — the "outsourceable door":

- **Probe-first gate:** at boot, if no token is stored, call `GET /api/nodeInfo` without an
  `Authorization` header. `200` → an upstream proxy authenticated us → mount `App` and never set
  the header. `401` → mount `AdminTokenGate` (today's behaviour, unchanged for direct/local use).
- `handleUnauthorized()` must not reload-loop when no token was stored (only clear+reload if a
  token was actually sent).

This keeps Kinhive auth-free: the app does not know about Basic auth, it only stops
insisting on owning the credential when someone in front already supplied it. It stays
compatible with Story 69 (delegated auth), and the in-app gate remains on (owner decision Q3).

Secondary: Caddy's injected Bearer must win over anything the client sends —
`header_up Authorization "Bearer {file token}"` overwrites, which is the intended semantics.

## 4. Security analysis

- **What stops a non-owner:** Caddy `basic_auth` on the whole site (`/` and `/api/*`) before any
  byte of UI or API is served. Behind it, the backend Bearer gate stays as defense in depth.
- **Real boundary:** with token injection, passing Basic auth = full owner authority. The Basic
  password is therefore the root credential; treat it like `admin.token`.
- **Brute force:** Caddy has no built-in rate limit. fail2ban is **not reliable here**: requests
  arrive via the mikr.us HTTPS frontend, so `remote_ip` is likely the mikr.us proxy, and banning
  it bans the owner too [unverified — check whether mikr.us sends `X-Forwarded-For`]. Mitigation
  that does not depend on IPs: a generated high-entropy password (>= 128 bits, e.g. 24 random
  base64 chars) + bcrypt (cost 14) makes online guessing infeasible. Rate limiting = optional
  follow-up (needs a Caddy build with a rate-limit module → custom image, more ops; not worth it).
- **Session handling:** none server-side. Browser caches Basic creds per origin until closed;
  "logout" = close the browser. Acceptable for one user; no MFA (owner accepted).
- **Plain-HTTP leak:** the Caddy port is also reachable directly on the IPv4 NAT pool port as
  plain HTTP. If the owner ever types the password there, it travels in cleartext. Mitigations:
  (1) Caddy serves only the configured `mikrus.cloud` host name and aborts any other `Host`
  (direct IP/port hits get no challenge, so no password prompt) — requires mikr.us to forward the
  original `Host` [unverified]; (2) docs: only use the `https://…mikrus.cloud` URL.
- **`/api` 401 interplay:** after deploy, unauthenticated `/api/*` returns Caddy's 401
  (`WWW-Authenticate: Basic`), not the backend's. The existing Ansible probe and the compose
  healthcheck hit `127.0.0.1:<web port>` directly, so they keep seeing the backend's 401 only if
  the web server moves to an internal loopback port (see §5) — the probe port must be updated.

## 5. Topology and port plan (host-network, pre-Story-69)

- Caddy: compose service, `network_mode: host`, listens on `[::]:30000+ID` (the pool port the
  `mikrus.cloud` name maps to; IPv6 bind required by mikr.us) and IPv4 for parity.
- Web: moves to an internal port on loopback, e.g. `127.0.0.1:3000`. Needs a new `WEB_HOST`
  env in `server.mts` (default unchanged = all interfaces; prod sets `127.0.0.1`). Without it,
  ufw alone must keep the internal port closed — weaker and fails AC5 (`ss -ltn` loopback-only).
- Backend: unchanged (`127.0.0.1:46815`).
- Iroh UDP `20000+ID`: unchanged, out of scope.
- ufw (`base` role): allow sshd port, Iroh UDP, Caddy TCP port; nothing else. The web port
  rule is replaced by the Caddy port rule (same number), so the ufw change is a no-op in rules
  but a change in what listens behind it.
- When Story 69 lands (bridge network), the same Caddyfile moves to `reverse_proxy web:3000`.

## 6. Ansible / infra shape

New role `proxy` (runs after `kinhive` in `playbooks/site.yml`), nothing host-specific in git:

```
infra/roles/proxy/
  defaults/main.yml      # proxy_enabled: true; proxy_image: caddy:2-alpine (pin digest);
                         # proxy_upstream_port: 3000;
                         # proxy_basic_auth_user_file / _hash_file:
                         #   "{{ lookup('env','HOME') }}/<private-secrets>/web_basic_auth_<host>"
                         # proxy_public_hostname: set in PRIVATE inventory only
  templates/Caddyfile.j2 # site = http://{{ proxy_public_hostname }}:{{ 30000 + mikrus_id }}
                         # basic_auth { {{ user }} {{ bcrypt_hash }} }
                         # reverse_proxy 127.0.0.1:{{ proxy_upstream_port }} {
                         #   header_up Authorization "Bearer {file./run/secrets/admin_token}"
                         # }  (exact placeholder syntax to confirm against Caddy 2 docs)
                         # catch-all :{{port}} { abort }   # non-matching Host
  tasks/main.yml         # 1. fail early if secret files missing on operator host (ghcr pattern)
                         # 2. slurp hash (no_log) → template Caddyfile mode 0600
                         # 3. read admin token from the backend volume
                         #    (/data/iroh/admin.token) or pin BACKEND_ADMIN_TOKEN from
                         #    <private-secrets> → file 0600 mounted read-only into Caddy
                         # 4. compose service `proxy` (add to docker-compose.prod.yml,
                         #    profile/override so local dev is unaffected)
                         # 5. caddy validate, then up -d; handler: caddy reload on Caddyfile change
                         # 6. verify: 401 unauthenticated on /, /api/activity;
                         #    200 with Basic creds on /api/nodeInfo (uri, no_log)
```

Changes to existing roles:

- `kinhive/templates/env.j2`: `WEB_PORT` → internal port, add `WEB_HOST=127.0.0.1`; the
  post-deploy `401` probe and the compose web healthcheck target the internal port.
- `base`: ufw rule names updated; values derived from `mikrus_id` as today.
- Private: `<private-inventory>` gets `proxy_public_hostname` per host;
  `<private-secrets>/` gets the bcrypt hash per host (generated with
  `caddy hash-password`, cost default) — plaintext password lives only in the owner's password
  manager. Add the hostname pattern to `<blocklist>`.

Admin token sourcing: pinning `BACKEND_ADMIN_TOKEN` from `<private-secrets>` is simpler and
idempotent; reading the generated `admin.token` from the volume couples the proxy to the backend
data layout. Recommend pinning [decision for implementer, low stakes].

## 7. Ops

- **Owner login:** open `https://<host>-<port>.mikrus.cloud`, browser Basic prompt, done; the UI
  loads without the token gate (after the §3 client change).
- **Cost:** one Alpine Caddy container, est. 20-40 MB RSS [unverified]; Story AC wants >= 400 MiB
  free after deploy — measure with `free -m` in the verify step.
- **Failure modes:**
  - Caddy down / bad Caddyfile → UI unreachable publicly. `caddy validate` before reload prevents
    most; break-glass: `ssh -L 3000:127.0.0.1:3000` to the host, then the UI on localhost with the
    admin token gate (still works because the in-app gate is kept).
  - Lost Basic password → regenerate hash in `<private-secrets>`, re-run playbook (needs only
    SSH). No IdP dependency, so no third-party lockout.
  - ufw mistake → same risk as today; `base` role already orders the SSH allow first.
  - mikr.us subdomain outage → break-glass SSH tunnel.

## 8. Recommendation

Caddy (`caddy:2-alpine`, host network, `[::]` on the pool port) with `basic_auth` (bcrypt,
generated high-entropy password, hash in `<private-secrets>/`) in front of the whole site,
injecting `Authorization: Bearer <admin token>` upstream; web moves to `127.0.0.1` via a new
`WEB_HOST` knob; managed by a new Ansible `proxy` role; SSH tunnel is the documented break-glass.

Required beyond infra (the story currently misses this): a **probe-first token gate** in the web
client, because Basic auth and the client's Bearer header share `Authorization`; without it AC3
fails and the UI reload-loops. Suggested slicing:

1. web: `WEB_HOST` knob + probe-first gate + no reload-loop when no token was sent (tests).
2. infra: `proxy` role, env/probe port changes, private inventory/secrets, docs/10-deployment.md.

## 9. Open items to verify on the host

- Does mikr.us forward the original `Host` and any `X-Forwarded-For` to the backend port?
- Caddy RSS on the 1 GiB host after deploy.
- Exact Caddy placeholder for reading the token from a file inside `header_up`
  (else template the token into the 0600 Caddyfile — acceptable, same secrecy class).
- Story 72 text still references GitHub login (Verification, AC4) and the bridge network —
  stale vs. the Option A / host-network reality; needs a requirements touch-up.
