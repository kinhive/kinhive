# Analysis: Compose Bridge Network and Delegated Auth

## Business Input

Source: authoritative design brief supplied by the user (free text) for the change "Compose bridge network + delegated auth", Story 69 (`requirements/[User-story-69]compose-bridge-network-and-delegated-auth.md`, to be written alongside this analysis). Consolidated:

- **Goal** — backend and web run in one docker compose stack where ONLY the web container can reach the backend API; the Iroh P2P (QUIC/UDP) plane stays internet-reachable; user auth is delegated to an external proxy via a documented contract instead of implemented in the app; the Ansible base role ships firewall defaults (only SSH + web port + Iroh UDP).
- **In-scope items** — (1) compose topology: dedicated bridge network, only web's TCP published, backend's Iroh UDP published, backend API (`BACKEND_STATS_PORT`) reachable only inside the compose network, with the IPv6 trade-off addressed explicitly (bridge + explicit IPv6 config vs host networking with the API bound to loopback only); (2) a `docs/10-deployment.md` "delegated auth" section: forward-auth pattern for nginx/traefik, headers the proxy must set/strip, "no user auth by default", any bearer-token mode opt-in (env-gated, default off) and positioned as defense in depth; (3) firewall defaults in the Ansible base role.
- **Out-of-scope items** — in-app user/session auth, TLS inside the stack, rate limiting in the app, CI workflow changes.
- **Constraints** — the backend also serves the P2P plane: Iroh QUIC on UDP (`IROH_BIND_PORT`, per-host e.g. `20123`) must stay reachable from the internet (it is the sync plane) while the HTTP control plane must not; the project should minimize custom in-app auth and leave "open doors" for outsourcable auth — the backend trusts its network perimeter; the direct-IPv6 QUIC path is measured to carry ~90 percent of transfer traffic and must not silently degrade to relays.

## Linked Work Items

No GitHub issue — GGQPA-XXX placeholder

(Story references: Story 69 — this change; Story 63 — `IROH_BIND_PORT` pinning (`specs/endpoint-runtime.md` § "UDP Bind Port Pinning"); Story 64 — persistent node identity `secret.key`; Story 65 — `docker-compose.prod.yml` + `docs/10-deployment.md`; Story 66 — Ansible deployment `infra/roles/base|docker|kinhive` and the live two-host measurement showing direct QUIC carrying ~890 MB vs ~0.36 MB relay, IPv6 being the larger share.)

## Project Fingerprint

- pnpm/turbo monorepo; Rust backend (`packages/backend`, axum + Iroh/SQLite/Cedar) and TypeScript web (`packages/web`, Ripple/TSRX; Node 24).
- Entry points: `backend-rs` binary (HTTP API + Iroh P2P in one process), web `node --experimental-transform-types src/server.mts` (static UI + `/api` reverse proxy), `health-probe` (container healthcheck).
- Testing: cargo-nextest (`packages/backend/tests/`, `/// Spec:` links enforced by `check:spec-links`), vitest (web), Playwright compose e2e (`docker-compose.yml` — not this story's file).
- Deployment: `docker-compose.prod.yml` + Ansible under `infra/` (roles base → docker → kinhive), run from the operator host against an out-of-git inventory (`mikrus_id` drives all port arithmetic). CI (`.github/workflows/ci.yml`) only builds/publishes images — deliberately untouched.
- Persistence/integration surfaces: SQLite + Iroh data under `IROH_DATA_DIR` (`/data/iroh` in the `backend-data` volume), QUIC/UDP P2P, GHCR images.

## Relevant Codebase Surface

- `docker-compose.prod.yml` — today: both services `network_mode: host`; backend env `IROH_DATA_DIR`, `IROH_BIND_PORT` (fallback `20123`), `BACKEND_STATS_PORT` (fallback `46815`); web env `WEB_PORT`, `BACKEND_STATS_HOST: 127.0.0.1`, `BACKEND_STATS_PORT`; header comment states host networking is deliberate ("Docker NAT breaks both" raw UDP and the host's IPv6 address) and that "the trade-off (no container network isolation) is accepted". This story rewrites the topology and that rationale.
- `packages/backend/src/lib.rs` — the HTTP listener binds `0.0.0.0:BACKEND_STATS_PORT` (`TcpListener::bind(format!("0.0.0.0:{}", port))`, ~line 691) — the exposure this change closes; `iroh_bind_port_from_env()`/`build_endpoint` (~lines 350–384) pin QUIC to `IROH_BIND_PORT` on `0.0.0.0` plus best-effort `[::]` (`bind_addr_with_opts(..., set_is_required(false))`); the axum `Router::new().route("/api/...", ...)` assembly (~line 577+) is where an opt-in bearer layer would attach.
- `packages/backend/src/bin/health-probe.rs` — probes `HEALTH_PROBE_HOST` (default `127.0.0.1`) + `BACKEND_STATS_PORT`; stays valid under bridge networking (same-container loopback).
- `packages/web/src/server.mts` — proxies `/api` to `http://${BACKEND_STATS_HOST}:${BACKEND_STATS_PORT}` forwarding `req.headers` verbatim (line ~88) — the reason header stripping is a proxy contract obligation, not an app change; `startWebServerFromEnv()` reads `BACKEND_STATS_HOST` (default `localhost`).
- `docs/10-deployment.md` — topology, mikr.us port scheme (`10000+ID` SSH, `20000+ID`/`30000+ID` TCP+UDP forwards, shared IPv4 + own public IPv6), "keep `BACKEND_STATS_PORT` … firewalled" (unfulfilled today), "put Cloudflare (or any reverse proxy) in front of `WEB_PORT`" (one line, no contract).
- `infra/roles/base/tasks/main.yml` — current comment: "No firewall changes (would risk locking out the operator on port-forwarded hosts)"; installs `ca-certificates curl gnupg`, sets timezone. This story replaces the no-firewall stance.
- `infra/roles/base/defaults/main.yml` — currently only `kinhive_timezone`; new firewall defaults land here.
- `infra/roles/kinhive/{tasks/main.yml,defaults/main.yml,templates/env.j2}` — generates `/opt/kinhive/.env` (`IROH_BIND_PORT={{ 20000 + mikrus_id }}`, `WEB_PORT={{ 30000 + mikrus_id }}`, `BACKEND_STATS_PORT=46815`), then `compose pull && up -d`; its `wait_for` (web TCP) and `ss -ulnH` (Iroh UDP) checks survive the topology change (they probe host-visible sockets).
- `specs/endpoint-runtime.md` — `§ "UDP Bind Port Pinning"` contract that keeps peers on the forwarded port; `specs/authorization.md` — the P2P entitlement/trust model (unchanged; explicitly NOT user auth).
- `packages/backend/src/config.rs` — `AppConfig::from_env` + `with_env_overrides` env-override test pattern (relevant if the bearer token were folded into `AppConfig`; the simpler `*_from_env()` helper pattern in `lib.rs` is preferred).

## Domain Concepts

### Reuse

- **Two-plane topology** — HTTP control plane (API + web UI) vs QUIC/UDP sync plane (`docs/10-deployment.md`, `specs/endpoint-runtime.md`); this change makes the split enforceable at the network level instead of by convention.
- **Env contract** — `IROH_BIND_PORT`, `WEB_PORT`, `BACKEND_STATS_PORT`, `BACKEND_STATS_HOST`, `RUST_LOG` (Story 65); only `BACKEND_STATS_HOST` changes meaning (loopback → compose DNS name `backend`).
- **`mikrus_id` port arithmetic** (Story 66) — the firewall rules derive from the same arithmetic as the compose `.env`.
- **P2P authorization** (`specs/authorization.md`, Cedar-based entitlements/trust) — stays the only authorization the backend enforces in-app.

### Extend

- **`docker-compose.prod.yml`** — from host networking (isolation traded away) to a dedicated bridge network with explicit IPv6; same two services, same images, same volume; the file header comment re-states the trade-off instead of dismissing it.
- **`docs/10-deployment.md`** — grows from runbook to integration contract: reverse-proxy forward-auth patterns, header obligations, LAN-only posture, bearer-token backstop, firewall behavior.
- **Ansible `base` role** — from "no firewall changes" to default-deny inbound with exactly three allows derived from `mikrus_id`.

### Introduce

- **`specs/deployment-security.md`** — new spec file with `§ "Network Perimeter"`, `§ "Delegated Auth Contract"`, `§ "Firewall Defaults"` and `§ "Live Direct-Path Gate"`; the `Spec:` link target for the deployment tests and the machine-readable home of the contract. Justified: `check:spec-links` requires every backend test to cite a spec section, and no existing spec covers the deployment perimeter.
- **Opt-in bearer guard** — superseded by the shipped admin token
  (`specs/operator-auth.md`): every `/api/*` route already requires it, mandatorily. No
  `BACKEND_API_TOKEN` is added — a second, opt-in token would duplicate the credential and
  reintroduce an unauthenticated mode the deployed gate does not have. See
  § Implementation outcome.
- **Compose network `kinhive-net`** — dedicated bridge network (with IPv6) as the perimeter that makes "only web can reach the backend API" a topology fact.

### Business Rules

- The app performs NO user authentication by default; the backend trusts its network perimeter (documented, explicit).
- The HTTP control plane (`BACKEND_STATS_PORT=46815`) must never be reachable from outside the compose network; the Iroh QUIC/UDP port (`IROH_BIND_PORT`, e.g. `20123`) MUST remain reachable from the internet — it is the sync plane.
- The HTTP credential is the shipped admin token (`BACKEND_ADMIN_TOKEN` / `<data>/admin.token`), mandatory on every `/api/*` route, compared in constant time and never logged (`specs/operator-auth.md`). There is no second token mode.
- Reverse-proxy contract: the proxy sets `X-Forwarded-Proto`, `X-Forwarded-For`, `X-Forwarded-Host`, `X-Forwarded-User` (post-auth) and strips client-supplied `X-Forwarded-User`, `Remote-User`, `X-Auth-*` — because `packages/web/src/server.mts` forwards request headers verbatim.
- Firewall defaults (Ansible base role): inbound default-deny; allows exactly SSH `10000+mikrus_id`/tcp, web `30000+mikrus_id`/tcp, Iroh `20000+mikrus_id`/udp; idempotent; SSH rule applied before the firewall is enabled.
- The direct-IPv6 QUIC path (~90% of transfer traffic, measured Story 66) must not degrade silently — a live direct-vs-relay gate is a rollout blocker.

## Strategic Approach

### Candidates

1. **Dedicated bridge network with explicit IPv6 config (recommended).** `kinhive-net` with `enable_ipv6: true` + fixed `ipam` v4/v6 subnets; web publishes `WEB_PORT`/tcp, backend publishes `IROH_BIND_PORT`/udp only; web → `http://backend:46815` over compose DNS. Meets "only web can reach the API" as a topology fact. Risk: Docker NAT (NAT66/DNAT, outbound masquerade rewriting the QUIC source port) may degrade direct QUIC — bounded by the pinned-port design and a hard live gate. Effort: M.
2. **Host networking + API bound to loopback only.** Keep `network_mode: host` (QUIC plane exactly as measured) and change the backend listener to `127.0.0.1` (one-line change at `packages/backend/src/lib.rs` ~line 691, optionally env-gated `BACKEND_STATS_BIND_ADDR`). The API becomes unreachable from any network. Weaker guarantee (any local process can reach the API; no container isolation) but zero risk to the sync plane. Effort: S. Chosen as the documented FALLBACK if candidate 1's live gate fails.
3. **Host networking + host firewall closing `BACKEND_STATS_PORT`.** No code/compose change; but Docker-published/host-network listeners are only as safe as the firewall, ufw does not filter Docker-published ports (and in host mode there is no compose perimeter at all), and "only the web container can reach it" is unfulfilled. Rejected as the primary mechanism; retained as defense in depth via candidate 1's deliverable 3.

### Recommendation

Candidate 1, with candidate 2 as a pre-decided rollback named in the docs and story.

### Rationale

Only candidate 1 satisfies the stated intent ("ONLY the web container can reach the backend API") as a structural guarantee rather than a convention. Its one real risk — QUIC degradation under NAT — is measurable in the same two-host setup that produced the ~90% direct-path numbers (Story 66's iptables byte-counter method), so the decision is data-gated, not faith-based. Candidate 2 is honest insurance: if the gate fails, the story still delivers its auth and firewall value with a tiny code change.

## Risks & Gaps

### Technical Risks

- **Outbound QUIC source-port rewrite under bridge NAT.** Docker masquerades container traffic, so outbound-initiated QUIC leaves from an ephemeral host port, not `IROH_BIND_PORT`; peers observing that address may try an unreachable one. Mitigation: pinned inbound port means no hole punching is required; live gate measures direct-vs-relay; knob: SNAT-to-pinned-port rule (`DOCKER-USER`/`POSTROUTING`); fallback: candidate 2.
- **IPv6 inbound path depends on Docker ip6tables NAT66** (Ubuntu 24.04, Docker 29.x — should be fine, not yet proven on these hosts). Mitigation: live gate on the IPv6 leg specifically (byte counters per family, as in Story 66); v6 subnet env-configurable.
- **Firewall lockout on `ufw enable`.** Mitigation: SSH allow first + verify before enabling; ufw's established/related rules keep the session; idempotent re-run; provider console as last resort.
- **Docker bypasses ufw for published ports** (DOCKER chain accepts ahead of ufw). Mitigation: the compose `ports:` list is the authoritative allow-list; ufw guards host-level listeners; documented; optional `DOCKER-USER` restrictions as follow-up.
- **Bearer-token shared secret lifecycle.** Mitigation: default off; rotation = env change + `up -d`; never logged (constant-time compare, `no_log`-style discipline).

### Product Risks

- **Sync regressions surface as "slow transfers"** rather than errors (relay fallback). Mitigation: the live gate is a rollout blocker, and `docs/10-deployment.md` Troubleshooting keeps the "peers connect only via relay" entry extended with bridge-mode checks.
- **Header-trust confusion** — operators may assume the app consumes `X-Forwarded-User`. Mitigation: the contract states the app ignores these headers entirely; they are operator-level signals for the proxy.

### Knowledge Gaps

- The Story 65 claim "Docker NAT breaks both" (raw UDP + host IPv6) predates any measurement under bridge + `enable_ipv6`; the Story 66 direct-path numbers were gathered under host networking. Live measurement under the new topology is required (this is the rollout gate, not a guess).
- Whether iroh's path/address bookkeeping tolerates NAT-mapped observed addresses on a server-style node is unverified under bridge networking; if it does not, candidate 2 is the fallback.
- ufw vs nftables state on fresh mikr.us Ubuntu 24.04 images (ufw is preinstalled on stock Ubuntu; verified only at live-run time).

### Open Questions

1. **[RESOLVED]** Which candidate is primary — bridge network (candidate 1) per the owner's intent, with host-networking + loopback API as named fallback.
2. **[RESOLVED — superseded]** Bearer mode scope: no `BACKEND_API_TOKEN` is introduced. The shipped admin token (`specs/operator-auth.md`) is mandatory on every `/api/*` route, so the story's "opt-in, default off" predicate cannot be met without weakening it. See § Implementation outcome.
3. **[DEFERRED to implementation/live run]** Final IPv6 subnet values and whether a SNAT-to-pinned-port rule is needed — decided by the live direct-QUIC gate.

## Ready-for-Canvas Checklist

- [x] Goal unambiguous
- [x] In/out of scope defined
- [x] Concepts mapped to code
- [x] Approach chosen
- [x] Open questions resolved or explicitly deferred

## Implementation outcome

Shipped on `feat/184-compose-bridge-network` (Story: #184), reconciled against `main` where the
premise had moved:

- **Topology.** `docker-compose.prod.yml` runs `backend` and `web` on `kinhive-net`
  (`enable_ipv6: true`; fixed `ipam` v4 and v6 ULA subnets, all env-overridable). `backend`
  publishes `${IROH_BIND_PORT}/udp` only and listens on `::` inside the network
  (`BACKEND_STATS_HOST`, overridable to `0.0.0.0`); `web` reaches it at the compose DNS name
  `backend` and publishes `${WEB_PUBLISH_HOST:-127.0.0.1}:${WEB_PORT}`, so the Story 72 Caddy
  perimeter (still on the host network, unchanged) reaches the UI on loopback.
- **No new token mode.** The story's opt-in `BACKEND_API_TOKEN` predicate collided with the
  shipped mandatory admin token, so the shipped contract wins and the delegated-auth contract
  documents the proxy's obligations instead of adding a second credential.
- **Firewall.** `infra/roles/base` already applies default-deny with SSH/web/Iroh allows ahead
  of `ufw --force enable`; this change adds the missing statement that Docker-published ports
  bypass ufw and that the compose `ports:` list is the authoritative allow-list.
- **Spec and tests.** `specs/deployment-security.md` is the new contract, enforced by
  `packages/web/src/deployment-topology.test.mts` (compose topology plus base-role firewall
  ordering) and `packages/web/src/server.test.mts` (verbatim header forwarding).
- **Deploy gate.** `relay`/`connectionpath` query the API through the web container when the
  backend publishes no host port.
- **Live gate deferred.** The two-host direct-QUIC measurement (`specs/deployment-security.md`
  § "Live Direct-Path Gate", marked **Not met:**) stays a rollout gate outside this change; no
  host was deployed or restarted.
