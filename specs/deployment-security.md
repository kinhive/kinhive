# Deployment Security Specification

Living contract for the production deployment's network perimeter: which plane is reachable
from where, what the app authenticates, what uid it runs under, and what the host firewall
guarantees. The operator runbook is `docs/10-deployment.md`. The HTTP credential itself is
specified in `specs/operator-auth.md`; the P2P plane's authorization model in
`specs/authorization.md`.

The stack carries two planes with opposite exposure requirements: the HTTP control plane
(`BACKEND_STATS_PORT`, the owner API) and the Iroh QUIC/UDP sync plane (`IROH_BIND_PORT`),
which peers must reach directly over the internet.

---

## § Network Perimeter

- **NETPERIM-001 (MUST).** `docker-compose.prod.yml` runs `backend` and `web` on one dedicated
  bridge network (`kinhive-net`); neither service uses `network_mode: host`. The optional
  `proxy` service (Caddy, `specs/operator-auth.md` § "Limitations") stays on the host network
  because it owns the host's public web port. <!-- invariant: NETPERIM-001 -->
- **NETPERIM-002 (MUST).** Only the web container reaches the HTTP API. `backend` publishes no
  TCP port; `web` reaches it at the compose DNS name `backend`, and the in-container listener
  accepts the compose network rather than a host address. A container outside `kinhive-net`
  has no route to `BACKEND_STATS_PORT`, and no host-level listener exists for it. <!-- invariant: NETPERIM-002 -->
- **NETPERIM-003 (MUST).** `backend` publishes exactly one port — `IROH_BIND_PORT`/udp — so the
  sync plane stays directly reachable and pinned to the forwarded port
  (`specs/endpoint-runtime.md` § "UDP Bind Port Pinning"). <!-- invariant: NETPERIM-003 -->
- **NETPERIM-004 (MUST).** `web` publishes only its `WEB_PORT`/tcp, on `WEB_PUBLISH_HOST`
  (default `127.0.0.1`): the perimeter proxy or an SSH tunnel reaches the UI, nothing else on
  the host's network does. <!-- invariant: NETPERIM-004 -->
- **NETPERIM-005 (MUST).** `kinhive-net` declares `enable_ipv6: true` with explicit IPv4 and
  IPv6 `ipam` subnets, so Docker's ip6tables DNAT can carry the pinned Iroh UDP port into the
  container. A bridge network without IPv6 config hides the host's public IPv6 and the
  direct-IPv6 QUIC path — the majority of transfer traffic — degrades to relays. Both subnets
  are env-overridable (`KINHIVE_NET_V4_SUBNET`, `KINHIVE_NET_V6_*`) so a host whose routed
  prefix overlaps the default ULA range can move the network. <!-- invariant: NETPERIM-005 -->

Enforcing tests: `packages/web/src/deployment-topology.test.mts`
(`production compose topology`), which reads `docker-compose.prod.yml` from the repository
root.

## § Container Runtime Identity

Both application containers run as a non-zero uid, so a compromise of the backend or the web
server does not begin at uid 0 on a host whose volume holds the node identity.

- **CONTAINER-001 (MUST).** Neither application image defaults to root and neither compose
  service runs as uid 0. `packages/backend/Dockerfile` builds its runtime stage from
  `gcr.io/distroless/cc-debian13:nonroot` (uid 65532); `packages/web/Dockerfile` builds its
  production runtime stage from `gcr.io/distroless/nodejs26-debian13:nonroot` (uid 65532);
  `docker-compose.prod.yml` passes `user:` explicitly on `backend` and `web`,
  env-overridable (`KINHIVE_BACKEND_UID`, `KINHIVE_WEB_UID`) and defaulting to the image uid, so
  a bind-mount deployment can match the account that owns its directories. Docker creates a named
  volume root-owned and an upgraded one holds a root-owned tree, so the `kinhive` role gives the
  data volume to `KINHIVE_BACKEND_UID` — one recursive `chown` from a throwaway container, skipped
  when every entry already belongs to it — before the stack starts. The `proxy` service is out of
  scope: third-party, on the host network, owning the host's public port. <!-- invariant: CONTAINER-001 -->

Enforcing tests: `packages/web/src/deployment-topology.test.mts`
(`container runtime identity`), which reads both Dockerfiles, `docker-compose.prod.yml` and the
`kinhive` role's defaults from the repository root.

## § Container Surface

The uid is where a compromise starts; the surface is what it finds there. The production pair
therefore carries only what the application needs, and the tools a test needs live in a separate
flavor of the same Dockerfile.

- **CONTAINER-002 (MUST).** Both Dockerfiles carry two runtime stages and production is the LAST
  stage, so a bare `docker build` and the GHCR publish path build the production image. In
  `packages/web/Dockerfile` the `runtime` stage is `gcr.io/distroless/nodejs26-debian13:nonroot` —
  no shell, no package manager, `ENTRYPOINT ["/nodejs/bin/node"]` — and `runtime-dev` is
  `node:${NODE_VERSION}-slim`; in `packages/backend/Dockerfile` `runtime` stays
  `gcr.io/distroless/cc-debian13:nonroot` and `runtime-dev` is
  `gcr.io/distroless/cc-debian13:debug-nonroot`. The compose-e2e rig (`docker-compose.yml`) builds
  `runtime-dev` for all four services. `docker-compose.prod.yml` gives `backend` and `web`
  `no-new-privileges`, `cap_drop: ["ALL"]` and `pids_limit: 256`, names the web command
  `["src/server.mts"]` because the image entrypoint already is the node binary, and probes web
  health with the absolute `/nodejs/bin/node` — there is no shell to expand a command string and no
  `node` on `PATH`; `scripts/deploy-gate.sh` reads the same path from `KINHIVE_NODE_BIN` for its
  in-container API probe. <!-- invariant: CONTAINER-002 -->

- **CONTAINER-003 (MUST).** `backend` and `web` run with `read_only: true` and a bounded writable
  `/tmp` (`tmpfs: ["/tmp:size=64m,mode=1777"]`). Nothing the application writes lives inside the
  image: the backend keeps its state on the `backend-data` volume at `/data/iroh` and its SQLite
  temporary files in that tmpfs, and the web server writes nothing. No deploy may therefore write
  into a running container: `scripts/hot-patch.sh` builds one image per service on the host —
  `FROM` the release digest the host records, plus the binary and migrations for the backend or
  the web tree for the web — records the image IDs in the deployment's `.env` and recreates the
  stack with `docker compose up -d`. <!-- invariant: CONTAINER-003 -->

Enforcing tests: `packages/web/src/deployment-topology.test.mts` (`container surface`), which reads
both Dockerfiles, `docker-compose.prod.yml` and `docker-compose.yml` from the repository root, and
`scripts/smoke-prod-images.sh`, which builds and boots the production pair, asserts both root
filesystems are read-only and that a `docker cp` into either container is refused. On a live host
the deploy gate's `images` gate accepts the image ID a hot-patch recorded.

## § Delegated Auth Contract

The app performs no user authentication: no accounts, no sessions, no login flow. The backend
trusts its network perimeter, and the only HTTP credential is the node admin token that gates
every `/api/*` route (`specs/operator-auth.md` § "Trust Boundary", OPAUTH-001). Authentication
of people is delegated to whatever sits in front of `WEB_PORT`.

- **DELEGAUTH-001 (MUST).** The web server forwards request headers to the backend verbatim, so
  a client that can reach `WEB_PORT` can supply any header it likes. The perimeter proxy
  therefore owns header hygiene for the deployment. <!-- invariant: DELEGAUTH-001 -->
- **DELEGAUTH-002 (MUST).** The proxy contract: after a successful authentication the proxy
  sets `X-Forwarded-Proto`, `X-Forwarded-For`, `X-Forwarded-Host` and `X-Forwarded-User`, and
  it strips `X-Forwarded-User`, `Remote-User` and `X-Auth-*` from the client request before
  setting its own. The app never reads these headers for an authorization decision; they are
  operator signals for the proxy and its logs. <!-- invariant: DELEGAUTH-002 -->

Two postures are supported, both documented in `docs/10-deployment.md`
§ "Delegated Auth (Reverse-Proxy Integration Contract)":

| Posture        | Who authenticates                                                        | What reaches `WEB_PORT`     |
| -------------- | ------------------------------------------------------------------------ | --------------------------- |
| External proxy | nginx `auth_request`, traefik `ForwardAuth`, the shipped Caddy challenge | the proxy only, on loopback |
| LAN-only       | the network                                                              | hosts on the LAN, no proxy  |

TLS termination and rate limiting belong to the proxy or the hosting provider's edge; the app
assumes both are in place and neither replaces the admin-token gate. The shipped Caddy
perimeter implements the external-proxy posture: it terminates the login challenge and injects
the pinned admin token upstream, so the owner never types the token behind it.

Enforcing tests: `packages/web/src/server.test.mts` (`proxies API requests including body and
method`, which asserts the verbatim forwarding).

## § Firewall Defaults

- **FIREWALL-001 (MUST).** The Ansible `base` role applies default-deny inbound with exactly
  three allows derived from the host's `mikrus_id`: the local sshd port
  (`kinhive_sshd_listen_port`, `22` — mikr.us NATs the external `10000+ID` to it), the public
  web port (`kinhive_web_port` = `30000+mikrus_id`, TCP) and the Iroh QUIC port
  (`kinhive_iroh_udp_port` = `20000+mikrus_id`, UDP), plus `kinhive_extra_allow_rules`. The
  allow rules are applied before the firewall is enabled, and a re-run reports no changes.
  `kinhive_firewall_enabled: false` skips the block for hosts behind an external firewall. <!-- invariant: FIREWALL-001 -->

Docker publishes container ports through its own iptables chains, which accept traffic ahead of
ufw's INPUT chain. The compose `ports:` declarations are therefore the authoritative
allow-list of the deployment (NETPERIM-002..004), and the ufw rules guard host-level listeners
— the perimeter proxy's public port and sshd.

Enforcing tests: `packages/web/src/deployment-topology.test.mts` (`base role firewall`), which
reads `infra/roles/base/` and asserts the allows and their ordering ahead of `ufw --force
enable`.

## § Live Direct-Path Gate

- **LIVEGATE-001 (MUST).** Before the bridge topology serves real traffic, a two-host rollout
  measures the sync plane: a share → invite → redeem transfer must show direct QUIC traffic
  (Iroh UDP byte counters dominating relay traffic) on both families. A regression to
  relay-only is a rollout blocker, and the documented fallback is host networking with the API
  left on its loopback default. **Met:** measured 2026-11-15 on two hosts running the same
  backend digest under this topology — 225 MB direct against 50 KB relay on IPv6, and 214 MB
  direct against 93 KB relay on IPv4 with the peer's IPv6 source dropped for the round. The
  counters are read on `DOCKER-USER`, not `INPUT`: the published UDP port is DNATed into the
  bridge network, so `INPUT` never sees the transfer. The method is recorded in
  `docs/10-deployment.md` § "Live direct-path gate". <!-- invariant: LIVEGATE-001 -->
