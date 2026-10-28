# User Story 72: Owner-only web access to both mikr.us hosts

## Status

State: Done
Readiness: Deployed and verified on both mikr.us hosts (2026-10-27/28) — Caddy basic-auth perimeter with owner login, 401 without credentials on every path, foreign-Host abort verified, extra basic-auth logins (test accounts) and access logging with user_id merged via PR #65, e2e test login removed on request. Closed as Done.
Related: Story 69 (compose bridge network and delegated auth), PR #29 (admin token), PR #65 (extra basic-auth users + access logging), `infra/` Ansible roles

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
  - **Corrected (2026-10-25):** the admin-token gate (Story 68 / PR #29) IS deployed — an unauthenticated `GET /api/activity` now returns `401`, not `200`. (An earlier draft of this section claimed the control plane was open; that was stale.)
  - The remaining exposure this story closes: the public UI shell is still served to anyone who can reach the web port, and the admin token travels as a bearer token over plain HTTP when the port is reached remotely.
- **`ufw` is active on both hosts** (allowing SSH `22`, the web port, and the Iroh UDP port) — activated 2026-10-25 as the containment step below. Direct web-port access is still possible from anywhere until the reverse proxy + firewall tightening in this story closes it.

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
- **Chosen (owner, 2026-10-25).**
- Weak points:
  - no MFA;
  - the password is sent on every request, though only over TLS;
  - brute-force protection needs a rate limit or fail2ban.

**B. Caddy + oauth2-proxy (GitHub OAuth, allowlist = `baterja`).**

- Real SSO with GitHub MFA, so there is no password to manage.
- Adds a container of about 15 to 25 MB RAM and needs a GitHub OAuth app per hostname (or one app with two callback URLs).
- Uses Caddy `forward_auth`, which matches the Story 69 contract exactly.
- Not chosen — owner picked A (basic auth) as sufficient for a single user (2026-10-25).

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

- **Dynamic subdomain (`dyn.example`)**: `serwer-numer_portu.dyn.example`, e.g. `host-a-30123.dyn.example`. Automatic SSL, no configuration. Requires the app to listen on one of the host's assigned IPv4 port-pool ports (e.g. `30123`, `30124`).
- **Dynamic subdomain (`mikrus.cloud`)**: `serwer-numer_portu.mikrus.cloud`. Requires the app to bind IPv6 (`::`), which the web container already does via `network_mode: host`.
- **Dedicated subdomain (panel, e.g. `moja.bieda.it`)**: also automatic SSL; requires the app to bind IPv6; more control over naming.

In all cases mikr.us terminates TLS itself and forwards plain HTTP/HTTPS to the backend port — the app does not need to manage certificates at all.

**This removes the entire ACME/DNS-01 problem from this story.** Caddy (or any auth proxy) only needs to handle authentication and reverse-proxying; TLS is handled upstream by mikr.us.

**Decision made (owner, 2026-10-25): the `mikrus.cloud` dynamic subdomain.**

- dynamic `dyn.example` (e.g. `host-a-30123.dyn.example`) — zero config, works with an assigned IPv4 port;
- **dynamic `mikrus.cloud` (CHOSEN)** — `serwer-numer_portu.mikrus.cloud`; requires the auth proxy to bind `::` (trivial, web already does via `network_mode: host`);
- dedicated `bieda.it` subdomain via the mikr.us panel — nicer name, same setup cost.

## Migration Plan

1. **Immediate containment (independent of this story):**
   - ~~hot-patch both hosts to master (admin token enforced on `/api/*`)~~ **Done 2026-10-25.**
   - ~~activate `ufw` with the existing role~~ **Done 2026-10-25** (SSH 22, web port, Iroh UDP allowed; all else denied).
2. Add a `proxy` role: a Caddy compose service, a `Caddyfile` template per host, and secrets from `<private-secrets>/`.
3. Add the chosen auth — **Option A: Caddy `basic_auth` with a bcrypt hash** (owner decision, 2026-10-25). The hash lives in `<private-secrets>/`, out of git.
4. Configure Caddy to inject the admin token header toward `web` and `backend`, and stop publishing web and backend ports to `0.0.0.0` (bridge network only).
5. Point the chosen subdomain at the auth proxy's port — **`mikrus.cloud` dynamic subdomain** (owner, 2026-10-25): `serwer-numer_portu.mikrus.cloud`, app binds `::` (already true via `network_mode: host`). No certificate setup is needed.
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

## Open Questions — RESOLVED (owner review, 2026-10-25)

1. Auth option — **RESOLVED: A (Caddy + basic_auth, bcrypt hash).** The owner confirmed basic auth is sufficient ("To mi wystarczy"); the GitHub-OAuth option (B) is not needed for a single user. Simpler, one `Caddyfile` block, no extra services.
2. Domain — **RESOLVED: the mikr.us `mikrus.cloud` dynamic subdomain** (`serwer-numer_portu.mikrus.cloud`, "Idziemy w to"). Requires the app to bind `::` (IPv6), which the web container already does via `network_mode: host`; mikr.us terminates TLS. No ACME/DNS-01.
3. In-app token gate behind the proxy — **RESOLVED: keep it enabled (defense in depth) for now.** The owner is indifferent and defers to whether Story 69 (which would make the token opt-in) is done; it is not, so the token gate stays on. Revisit when Story 69 lands.

## Acceptance Criteria

1. Given either host today, when the containment step is applied, then an unauthenticated `GET /api/activity` via the public web port returns `401` or is refused, and `ufw` is active.
2. Given the proxy is deployed, when an unauthenticated browser opens `https://<host-name>/`, then it is redirected to login (B) or challenged (A), and no UI or API content is served.
3. Given the owner authenticates, when the UI loads, then all API calls succeed without entering the admin token manually.
4. Given a different identity (another GitHub account, or wrong credentials), when it attempts access, then every request is refused.
5. Given `ss -ltn` on a host, when inspected, then web and backend ports are bound to the bridge network or loopback only, and only the proxy port, SSH and Iroh are public.
6. Given the playbook, when it is re-run, then it reports no changes, and secrets never appear in the repository.
