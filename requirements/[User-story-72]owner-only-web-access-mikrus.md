# User Story 72: Owner-only web access to both mikr.us hosts

## Status

State: Defined
Readiness: Planned only. Pick an auth option (Open Questions) before implementing. Depends on Story 69 (delegated auth contract, compose bridge network).
Related: Story 69 (compose bridge network and delegated auth), PR #29 (admin token), `infra/` Ansible roles

## Story

As the owner of the two Kinhive hosts (host-a, host-b), I want to open each host's web app from my browser over HTTPS, behind an authentication layer that only I can pass, so that I can operate the nodes remotely without exposing the control plane to anyone else.

## Problem

Facts checked on both hosts (2026-10-24):

- **Base system:** Ubuntu 24.04, 1 GiB RAM (about 670 MiB free), 9.8 GB disk (6.2 GB free).
- **No reverse proxy is installed** (no nginx, caddy, traefik or certbot).
  - `/opt/noobs` (the mikr.us helper repo) on these hosts only contains shell-comfort actions (`chce_aliasy`, `chce_narzedzia`, `chce_usera`…), with no proxy installer.
- **Network:** IPv4 is reachable only through the mikr.us NAT ports (`10000+ID` SSH, `20000+ID`, `30000+ID`). Each host has a public `/128` IPv6.
- **The web container listens on `*:30123` / `*:30124` and is publicly reachable over IPv4.**
  - It proxies `/api/*` to the backend.
  - The currently deployed build predates the admin-token gate (PR #29).
  - As a result, `GET http://host-a.mikrus.xyz:30123/api/activity` returns `200` to anyone. The same holds for host-b.
  - This is an open control plane and must be closed independently of this story (see AC 1).
- **`ufw` is inactive on both hosts.**
  - The firewall role exists but has not been applied with the current inventory.

## Desired Outcome

- **Public HTTPS entry with a trusted certificate.**
  - Each host serves its UI over HTTPS on a hostname with a trusted certificate.
  - The entry is fronted by a reverse proxy running as a compose service on the Story 69 bridge network. Caddy is preferred: small footprint, single binary, forward-auth built in. TLS/ACME is not Caddy's job here — mikr.us terminates it upstream (see "Hostname and Certificates").
- **Only the owner gets through.**
  - The proxy authenticates the owner before any request reaches the web or backend container.
  - All other requests get `401` or a redirect to login, and never see the UI or the API.
- **Kinhive keeps no auth logic of its own.**
  - After authenticating, the proxy injects `Authorization: Bearer <admin token>` toward the backend (token read from a file on the host), so the in-app token gate is satisfied transparently.
  - This follows the delegated-auth contract from Story 69.
- **Direct ports are closed.**
  - The web and backend ports are no longer published on public interfaces; only the proxy port is.
  - `ufw` is active and allows only SSH (local port 22), the Iroh QUIC port and the proxy port.
- **Ansible-managed and idempotent.**
  - Everything is managed by the existing `infra/` Ansible roles and deployed from Hermes.
  - Secrets (OAuth client secret, admin token, basic-auth hash) live in the out-of-git `<private-secrets>/`.

## Options

**A. Caddy + basic_auth (bcrypt hash).**

- Simplest option: one `Caddyfile` block and no extra services. RAM use is about 20 to 30 MB.
- It works for a single user.
- Weak points:
  - no MFA;
  - the password is sent on every request, though only over TLS;
  - brute-force protection needs a rate limit or fail2ban.

**B. Caddy + oauth2-proxy (GitHub OAuth, allowlist = `baterja`).**

- Real SSO with GitHub MFA, so there is no password to manage.
- Adds a container of about 15 to 25 MB RAM and needs a GitHub OAuth app per hostname (or one app with two callback URLs).
- Uses Caddy `forward_auth`, which matches the Story 69 contract exactly.
- **Recommended.**

**C. Authelia (local users, TOTP/WebAuthn).**

- Full MFA without any third-party IdP.
- Needs more config, Redis is optional, and RAM use is about 30 to 60 MB.
- Overkill for a single user.

**D. Tailscale / WireGuard only (no public entry).**

- Strongest isolation: nothing public, and access only from the owner's tailnet devices.
- Every client device needs Tailscale; the userspace mode fits mikr.us containers.
- The UI cannot be reached from a device that is not enrolled.
- Can be combined with A or B later.

**E. Cloudflare Tunnel + Access.**

- No open ports and a policy limited to the owner's email.
- Adds a third-party dependency and TLS termination at Cloudflare, which conflicts with self-hosting intent.

## Hostname and Certificates

**Verified (2026-10-25): mikr.us provides free subdomains with automatic HTTPS. No ACME setup is needed.**

Per https://wiki.mikr.us/darmowa_subdomena_dla_vps/:

- **Dynamic subdomain (`wykr.es`)**: `serwer-numer_portu.wykr.es`, e.g. `host-a-30123.wykr.es`. Automatic SSL, no configuration. Requires the app to listen on one of the host's assigned IPv4 port-pool ports (e.g. `30123`, `30124`).
- **Dynamic subdomain (`mikrus.cloud`)**: `serwer-numer_portu.mikrus.cloud`. Requires the app to bind IPv6 (`::`), which the web container already does via `network_mode: host`.
- **Dedicated subdomain (panel, e.g. `moja.bieda.it`)**: also automatic SSL; requires the app to bind IPv6; more control over naming.

In all cases mikr.us terminates TLS itself and forwards plain HTTP/HTTPS to the backend port — the app does not need to manage certificates at all.

**This removes the entire ACME/DNS-01 problem from this story.** Caddy (or any auth proxy) only needs to handle authentication and reverse-proxying; TLS is handled upstream by mikr.us.

**Decision needed:** pick one subdomain form:

- dynamic `wykr.es` (e.g. `host-a-30123.wykr.es`) — zero config, works today with the existing `30123`/`30124` bind;
- dynamic `mikrus.cloud` — requires the auth proxy to bind `::` (trivial);
- dedicated `bieda.it` subdomain via the mikr.us panel — nicer name, same setup cost as the above.

## Migration Plan

1. **Immediate containment (independent of this story):**
   - ~~hot-patch both hosts to master (admin token enforced on `/api/*`)~~ **Done 2026-10-25.**
   - ~~activate `ufw` with the existing role~~ **Done 2026-10-25** (SSH 22, web port, Iroh UDP allowed; all else denied).
2. Add a `proxy` role: a Caddy compose service, a `Caddyfile` template per host, and secrets from `<private-secrets>/`.
3. Add the chosen auth (Option B: an oauth2-proxy service plus a GitHub OAuth app; secrets out of git).
4. Configure Caddy to inject the admin token header toward `web` and `backend`, and stop publishing web and backend ports to `0.0.0.0` (bridge network only).
5. Pick the mikr.us subdomain form (dynamic `wykr.es` / `mikrus.cloud`, or a dedicated `bieda.it` subdomain via the panel) and point it at the auth proxy's port. No certificate setup is needed.
6. Update `docs/10-deployment.md`: access flow, rotating secrets, recovery when the IdP is unavailable (SSH tunnel `ssh -L` to the bridge as a break-glass path).

## Verification

- From an unauthenticated client, the hostname returns `302`/`401` for `/` and `/api/activity`.
- Direct `:30123` / `:30124` web-port access is refused.
- After GitHub login as `baterja`, the UI loads and API calls succeed without the in-app token gate. A different GitHub account is refused with `403`.
- `ufw status` shows only the expected ports, on both IPv4 and IPv6.
- The chosen mikr.us subdomain serves the auth-gated UI over HTTPS (verified reachable, certificate valid — mikr.us-managed, no action needed on the host).
- Memory headroom after deploy is at least 400 MiB free on both hosts.
- Ansible is idempotent: a second `ansible-playbook` run reports `changed=0`.

## Risks

- 1 GiB RAM budget: Option C or extra sidecars could squeeze the backend. Measure after deploy.
- ~~ACME on NAT'd IPv4 may need DNS-01~~ — not applicable; mikr.us handles TLS termination (see "Hostname and Certificates").
- Lockout if the IdP is down or misconfigured. Mitigation: break-glass SSH tunnel documented and tested.
- Token injection means anyone past the proxy has full owner authority. The proxy allowlist is therefore the real security boundary and must be tested (AC 4).

## Out of Scope

- Multi-user access or roles.
- Exposing the Iroh/QUIC port through the proxy (P2P stays direct).
- Replacing the in-app admin token (it stays as defense in depth; Story 69 decides whether it becomes opt-in).

## Open Questions

1. Auth option: B (GitHub OAuth, recommended), A (basic auth), D (Tailscale only), or B+D?
2. Domain: the owner's own domain (which one, and which DNS provider for DNS-01), or a mikr.us subdomain?
3. Should the in-app token gate stay enabled behind the proxy (defense in depth), or rely solely on the proxy once Story 69 makes the token opt-in?

## Acceptance Criteria

1. Given either host today, when the containment step is applied, then an unauthenticated `GET /api/activity` via the public web port returns `401` or is refused, and `ufw` is active.
2. Given the proxy is deployed, when an unauthenticated browser opens `https://<host-name>/`, then it is redirected to login (B) or challenged (A), and no UI or API content is served.
3. Given the owner authenticates, when the UI loads, then all API calls succeed without entering the admin token manually.
4. Given a different identity (another GitHub account, or wrong credentials), when it attempts access, then every request is refused.
5. Given `ss -ltn` on a host, when inspected, then web and backend ports are bound to the bridge network or loopback only, and only the proxy port, SSH and Iroh are public.
6. Given the playbook, when it is re-run, then it reports no changes, and secrets never appear in the repository.
