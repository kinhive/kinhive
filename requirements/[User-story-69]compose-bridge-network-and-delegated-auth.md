# User Story 69: Compose Bridge Network with Delegated Auth

## Status

- State: Defined
- Readiness: Specified and unblocked; implementation must close the two live-measurement gates (direct-QUIC-under-bridge, firewall no-lockout) before rollout. Not yet implemented.
- Related: Story 63 (`IROH_BIND_PORT` pinning), Story 64 (`secret.key` node identity), Story 65 (`docker-compose.prod.yml` + `docs/10-deployment.md`), Story 66 (Ansible deployment, `infra/`)

## Story

As an operator running Kinhive on small VPSes,
I want the production stack to run on a dedicated compose bridge network where only the web container can reach the backend API, a documented contract for delegating authentication to a reverse proxy, and sane firewall defaults in the Ansible base role,
so that the HTTP control plane is not reachable from the internet while the Iroh P2P plane stays directly reachable, and auth can be outsourced to nginx/traefik instead of growing inside the app.

## Problem

- `docker-compose.prod.yml` runs both services with `network_mode: host` and the backend API binds `0.0.0.0:BACKEND_STATS_PORT` (`packages/backend/src/lib.rs`, `TcpListener::bind(format!("0.0.0.0:{}"))`), so the HTTP control plane is reachable from outside the host. The file's own comment says "keep it firewalled" — but nothing in the repo or the Ansible roles does that today (`infra/roles/base/tasks/main.yml` explicitly makes "No firewall changes").
- Two planes share one container network today: the Iroh QUIC/UDP plane on `IROH_BIND_PORT` (per-host, e.g. `20123`) which MUST stay internet-reachable (it is the sync plane), and the HTTP plane on `BACKEND_STATS_PORT=46815` which must NOT be. Host networking cannot express "reachable only by the web container".
- There is no user authentication in the app and there should not be a full auth stack in it — but there is also no documented contract telling an operator how to put nginx/traefik (forward-auth, TLS termination, rate limiting) in front, which headers the proxy must set or strip, and what the app does and does not enforce. `packages/web/src/server.mts` forwards request headers to the backend verbatim (`headers: req.headers`), so header hygiene is a deployment-contract concern, not an app feature.
- Docker host networking also means no container network isolation (accepted in Story 65 on a single-purpose host, but it is exactly what exposes the API).

## Desired Outcome

1. **Compose topology (`docker-compose.prod.yml`)** — a dedicated bridge network (compose network `kinhive-net`) shared by `backend` and `web`:
   - `web` publishes only TCP `WEB_PORT` to the host.
   - `backend` publishes only the Iroh QUIC/UDP port `IROH_BIND_PORT` (e.g. `20123`) to the host; it publishes NO TCP port.
   - The backend API (`BACKEND_STATS_PORT=46815`) is NOT published and is reachable only from inside the compose network; the web service reaches it at `http://backend:46815` (`BACKEND_STATS_HOST: backend`, compose DNS).
   - The network has explicit IPv6 config (`enable_ipv6: true` + fixed `ipam` subnets for v4 and v6) so the direct IPv6 QUIC path — measured on the live two-host setup to carry the majority of transfer traffic — is preserved behind Docker's NAT. The IPv6 trade-off is written down in the file header and `docs/10-deployment.md` (see Risks): bridge + IPv6 config vs. host networking with the API bound to loopback only.
   - Container healthchecks keep working unchanged (both probes already target `127.0.0.1` inside their own container).
2. **Delegated auth contract (`docs/10-deployment.md`) — new section `## Delegated Auth (Reverse-Proxy Integration Contract)`**:
   - States plainly: the app performs NO user authentication by default; the backend trusts its network perimeter. The HTTP plane is guarded by topology (this story) and optionally by a front proxy.
   - Two supported postures: (a) **behind an external auth proxy** (nginx `auth_request` / traefik `ForwardAuth` forward-auth pattern, TLS termination, rate limiting), and (b) **LAN-only** (no proxy, web reachable only on the LAN).
   - The proxy contract: headers the proxy MUST set (`X-Forwarded-Proto`, `X-Forwarded-For`, `X-Forwarded-Host`, and `X-Forwarded-User` after successful auth) and headers it MUST strip from client requests before setting its own (`X-Forwarded-User`, `Remote-User`, other `X-Auth-*` — because the web proxy forwards headers verbatim).
   - Rate limiting and TLS are the proxy's job; the app assumes it runs behind them.
   - An **opt-in bearer-token mode** as defense in depth: env `BACKEND_API_TOKEN`, default unset/empty = off. When set, the backend requires `Authorization: Bearer <token>` on all `/api` routes (401 otherwise), compared in constant time. Explicitly positioned as a perimeter-breach backstop for the HTTP plane — not a user/auth system; the P2P plane keeps its own entitlement/trust authorization (`specs/authorization.md`).
3. **Firewall defaults in the Ansible base role (`infra/roles/base/`)** — default-deny inbound with exactly three allowed services, ports derived from `mikrus_id`: SSH `10000+mikrus_id`/tcp, web `30000+mikrus_id`/tcp, Iroh `20000+mikrus_id`/udp. Idempotent, safe to re-run, and cannot lock the operator out of SSH. The current "No firewall changes" comment is replaced.

## Migration Plan

1. Rework `docker-compose.prod.yml`: drop `network_mode: host`, add `kinhive-net` (`enable_ipv6: true`, fixed `ipam` v4/v6 subnets), `backend` publishes `${IROH_BIND_PORT}:${IROH_BIND_PORT}/udp` only, `web` publishes `${WEB_PORT}/tcp` only and sets `BACKEND_STATS_HOST: backend`; update the header comment (the old "no container network isolation is accepted" rationale is retired).
2. Add `specs/deployment-security.md` (sections `§ "Network Perimeter"`, `§ "Delegated Auth Contract"`, `§ "Optional Bearer Token"`) as the spec target for the new tests and the docs contract.
3. Implement the opt-in bearer guard in `packages/backend/src/lib.rs` (a router layer on the `/api` routes, gated on `BACKEND_API_TOKEN`; helper `api_bearer_token_from_env()` next to `iroh_bind_port_from_env()`), plus `packages/backend/tests/api_bearer_token.rs` with `/// Spec: specs/deployment-security.md § "Optional Bearer Token"` links.
4. Add the `## Delegated Auth (Reverse-Proxy Integration Contract)` section to `docs/10-deployment.md`, update its `## Topology` and `## Port mapping` sections for the bridge topology, and document the IPv6 trade-off + the live gate.
5. Add firewall defaults to `infra/roles/base/` (`ufw` driven idempotently; new defaults in `infra/roles/base/defaults/main.yml`, e.g. `kinhive_firewall_enabled: true`; collection pin in a new `infra/requirements.yml` if `community.general.ufw` is used).
6. Live rollout on the two mikr.us hosts with the direct-QUIC gate (below). If the gate fails, fall back to host networking with the API bound to loopback only (candidate B in the analysis) and keep the delegated-auth + firewall deliverables unchanged.
7. `.github/workflows/ci.yml` stays untouched (standing rule). The compose e2e (`docker-compose.yml`) is not changed by this story.

## Verification

- Compose contract: `docker compose -f docker-compose.prod.yml config` renders the bridge network with IPv6 enabled; from the host, `BACKEND_STATS_PORT` has no listening TCP socket (`ss -tln`), `WEB_PORT` and `IROH_BIND_PORT` (UDP) do; from a throwaway container outside `kinhive-net`, the backend API is unreachable; from the web container, `http://backend:46815/api/nodeInfo` answers.
- Live P2P gate (same method as Story 66): a share→invite→redeem between the two hosts must show DIRECT QUIC traffic (iptables INPUT byte counters on `20000+mikrus_id`/udp well above relay traffic); a regression to relay-only is a rollout blocker.
- Bearer mode: with `BACKEND_API_TOKEN` unset, `/api` answers unauthenticated (status quo); with it set, `/api` without/with a wrong bearer returns 401, with the right one returns 200; CI gates (`check:spec-links`, `cargo fmt`, `clippy --tests -D warnings`, `cargo nextest`) pass.
- Ansible: `ansible-playbook --syntax-check` green; a real run opens exactly SSH + web/tcp + Iroh/udp and nothing else; a second run reports no changes; SSH access survives `ufw enable`.
- Docs: `docs/10-deployment.md` contains the delegated-auth contract with the header set/strip tables and states "the app performs no user authentication by default".

## Risks

- **Docker NAT may degrade the direct QUIC path** — under bridge networking outbound QUIC is masqueraded (source port ≠ `IROH_BIND_PORT`) and inbound IPv6 depends on Docker's ip6tables DNAT; the Story 65 comment claims "Docker NAT breaks both". The pinned-port design removes the need for hole punching, but this must be validated live, not assumed. Mitigation: the live P2P gate above; optional SNAT-to-pinned-port rule in `DOCKER-USER`/`POSTROUTING` as a knob; documented fallback to host networking + loopback-bound API.
- **Firewall lockout** — enabling a default-deny firewall over an SSH session can sever the operator's only access. Mitigation: the SSH allow rule is applied and verified before `ufw enable`; ufw's established/related rules keep the running session; keep the mikr.us console/VNC path in mind as the last resort.
- **Docker bypasses ufw for published ports** — Docker's own iptables chains accept published traffic ahead of ufw. Mitigation: the compose `ports:` declarations are themselves the allow-list (only web/tcp + Iroh/udp are published); ufw guards host-level listeners and anything else. Documented in the deployment guide; optional `DOCKER-USER` hardening noted as follow-up.
- **Bearer token adds a shared secret to operate** (`BACKEND_API_TOKEN` in `.env`). Mitigation: default off; documented as defense in depth only; rotation = change env + `docker compose up -d`.
- **Header spoofing through the verbatim web proxy** — a client can send `X-Forwarded-User` directly if it can reach the web port. Mitigation: the contract requires the front proxy to strip/overwrite these headers; the app deliberately does not trust them.
- **IPv6 subnet choice collides with host addressing** — the fixed v6 ULA subnet must not overlap the host's routed prefix. Mitigation: subnet is env-configurable in the compose file; called out in the deployment guide.

## Out of Scope

- Any in-app user/session auth (users, passwords, OAuth, login UI). The app keeps zero user auth by default.
- TLS inside the stack (termination belongs to the front proxy or the mikr.us subdomain service).
- CI workflow changes (`.github/workflows/ci.yml` untouched) and the compose e2e file (`docker-compose.yml`).
- Rate limiting inside the app.
- The P2P plane's own authorization model (`specs/authorization.md` — entitlements/trust), which is unchanged.

## Acceptance Criteria

- [ ] Given `docker-compose.prod.yml`, When inspected, Then `backend` and `web` share one dedicated bridge network (`kinhive-net`) with `enable_ipv6: true` and fixed `ipam` subnets for IPv4 and IPv6, and neither service uses `network_mode: host`.
- [ ] Given the running stack, When the host's TCP listeners are inspected, Then `WEB_PORT` is listening and `BACKEND_STATS_PORT` has no host-level listener; the only UDP listener is `IROH_BIND_PORT`.
- [ ] Given the running stack, When a container outside `kinhive-net` tries `http://backend:46815` (or the host IP at `BACKEND_STATS_PORT`), Then the connection fails; and from the `web` container `http://backend:46815/api/nodeInfo` succeeds.
- [ ] Given the web service config, When read, Then `BACKEND_STATS_HOST` is `backend` (compose DNS) and the `/api` proxy behavior is unchanged (`packages/web/src/server.mts`).
- [ ] Given the two-host deployment, When a share→invite→redeem transfer runs, Then direct QUIC carries the traffic (iptables INPUT byte counters on the Iroh UDP port dominate relay traffic) — bridge networking must not push peers onto relays.
- [ ] Given `docs/10-deployment.md`, When read, Then it contains `## Delegated Auth (Reverse-Proxy Integration Contract)` stating the app performs no user authentication by default and the backend trusts its network perimeter, and it documents both postures (external auth proxy / LAN-only).
- [ ] Given the contract section, When read, Then it lists the headers the proxy must set (`X-Forwarded-Proto`, `X-Forwarded-For`, `X-Forwarded-Host`, `X-Forwarded-User`) and the headers it must strip from client requests (`X-Forwarded-User`, `Remote-User`, `X-Auth-*`), with the reason (the web proxy forwards request headers verbatim).
- [ ] Given `BACKEND_API_TOKEN` unset or empty, When `/api` is called, Then no authentication is required (default off).
- [ ] Given `BACKEND_API_TOKEN` set, When `/api` is called without `Authorization: Bearer <token>` or with a wrong token, Then the response is 401; with the correct token it passes; the token is compared in constant time and never logged.
- [ ] Given the bearer mode code, When CI runs, Then `check:spec-links` (tests link `specs/deployment-security.md § "Optional Bearer Token"`), `cargo fmt --check`, `clippy --tests -- -D warnings`, and `cargo nextest` all pass.
- [ ] Given `infra/roles/base/`, When it runs with `mikrus_id`, Then inbound is default-deny with exactly three allows: `10000+mikrus_id`/tcp (SSH), `30000+mikrus_id`/tcp (web), `20000+mikrus_id`/udp (Iroh) — and the SSH rule is in place before the firewall is enabled.
- [ ] Given a host where the base role already ran, When it runs again, Then it reports no changes (idempotent) and SSH access is preserved throughout.
- [ ] Given the deployment guide, When the firewall behavior is read, Then it documents that Docker-published ports bypass ufw and that the compose `ports:` declarations are the authoritative allow-list.
- [ ] Given `docker-compose.prod.yml`'s header comment, When read, Then the IPv6 trade-off is stated explicitly: bridge networking needs explicit IPv6 config or the direct-IPv6 QUIC path (majority of transfer traffic) degrades to relays — with the host-networking-plus-loopback-API alternative named as the documented fallback.
