# Deployment

How to run Kinhive in production on small self-hosted VPS hosts. Written for the
two-host setup used to exercise real peer-to-peer traffic, but a single host works the
same way.

## Topology

Each host runs the same stack from `docker-compose.prod.yml`:

- **backend** (`backend-rs`) — HTTP API plus the Iroh QUIC/UDP P2P endpoint. State lives in
  the `backend-data` volume at `/data/iroh` (SQLite stores, Iroh blob/doc stores).
- **web** — static UI + `/api` reverse proxy to the backend on `127.0.0.1`.

Both containers use `network_mode: host`. The Iroh endpoint must see raw UDP and the host's
IPv6 address to accept direct peer connections; Docker NAT would break both.

## Images

CI builds both images in the `docker-build-and-compose-e2e` job and the `Docker Image
Publish` job (`.github/workflows/ci.yml`) pushes them to GHCR on every push (after the full
test suite passes):

- `ghcr.io/baterja/kinhive-backend` (distroless, contains `backend-rs` + `health-probe`)
- `ghcr.io/baterja/kinhive-web` (node-slim)

Tags: `latest` (master only), `sha-<short sha>`, and the branch name. Never build these images
on the target VPS — the Rust release build does not fit in 1 GB of RAM.

GHCR packages are **private by default**. On each host either log in:

```bash
docker login ghcr.io -u <github-user> -p <PAT with read:packages>
```

or make both packages public (package settings → Change visibility) and skip auth.

## Host requirements

- 1 vCPU / 1 GB RAM runs the stack comfortably (backend + web ≈ 300–500 MB total).
- Disk: images ≈ 1 GB; the rest is sync data (blobs + shared files) in the `backend-data`
  volume. Size it to the data you actually sync.
- Linux with Docker (any distro the host offers).

## Port mapping (mikr.us example)

mikr.us VPSes share one public IPv4 across many hosts and forward per-user ports:
`10000+ID` = SSH, `20000+ID` and `30000+ID` forward **TCP and UDP**; five extra panel ports
are TCP-only. Each host also has its own public IPv6 (no NAT).

For a host with ID `123` on `srvNN.mikr.us`:

| Purpose            | Env var          | Value   | Public endpoint                  |
| ------------------ | ---------------- | ------- | -------------------------------- |
| Iroh QUIC (UDP)    | `IROH_BIND_PORT` | `20123` | `srvNN.mikr.us:20123` (UDP)      |
| Web UI + API (TCP) | `WEB_PORT`       | `30123` | `http://srvNN.mikr.us:30123`     |
| SSH                | —                | `10123` | `ssh root@srvNN.mikr.us -p10123` |

`IROH_BIND_PORT` pins the QUIC/UDP socket to the forwarded port (see
`specs/endpoint-runtime.md` § "UDP Bind Port Pinning") so peers connect directly instead of
hole punching or relaying. `BACKEND_STATS_PORT` stays at its default (`46815`) and the
backend binds it to `127.0.0.1` (`specs/operator-auth.md` § "Network Binding"): only the
web server on the same host can reach the API, and every `/api` route additionally
requires the admin token.

IPv6: both hosts have their own public IPv6, so peer connections can also go IPv6-to-IPv6
directly (no port forwarding involved).

## Automated deployment with Ansible (recommended)

Host setup and stack deployment are automated with the Ansible code in `infra/`
(roles `base` → `docker` → `kinhive`), run **from your own machine — not CI**:

```bash
ansible-playbook -i <private-inventory> infra/playbooks/site.yml
```

The real inventory (hostnames, SSH ports, key paths) and the GHCR PAT live in a
private directory **outside git** — the repository only contains placeholder
values. Per-host ports derive from the `mikrus_id` variable (`IROH_BIND_PORT` =
`20000+ID`, `WEB_PORT` = `30000+ID`). The `base` role also installs and enables a
host firewall (`ufw`) that allows only SSH, `WEB_PORT` (TCP) and `IROH_BIND_PORT`
(UDP) — set `kinhive_firewall_enabled: false` for hosts that carry an external
firewall. The SSH allow covers the LOCAL sshd port
(`kinhive_sshd_listen_port`, `22` by default): on mikr.us the external
`kinhive_ssh_port` (`10000+ID`) is NAT'd to it. Double-check both values
before the first run. The
playbooks are idempotent: re-run them anytime; a second run reports no changes.

The deploy verify step also probes `/api/nodeInfo` on the web port and fails the
play unless it answers `401` — this proves the web `/api` proxy reaches the
backend and the admin-token gate is on (`specs/web-infrastructure.md` §
"API Proxy", WEBPROXY-002). A deploy that leaves `/api` dead (`502`) or the gate
off (`200`) is rejected instead of passing silently.

See `infra/README.md` for the layout and prerequisites.

## First boot (manual reference)

The Ansible flow above automates these steps; they are listed for understanding
and for hosts where automation is not desired.

```bash
# on each host
git clone <this repo> && cd kinhive   # only for the compose file + docs
cp docker-compose.prod.yml /opt/kinhive/
cd /opt/kinhive
echo "IROH_BIND_PORT=20123" > .env           # per-host values
echo "WEB_PORT=30123" >> .env
docker compose -f docker-compose.prod.yml pull
docker compose -f docker-compose.prod.yml up -d
```

Then create a share in the web UI on host A, generate a ticket, and redeem it from host B's
UI. Files sync directly between the two hosts over QUIC.

## Admin token

The control plane (`/api/*`) requires the node's admin token
(`specs/operator-auth.md`). On first boot the backend generates it at
`/data/iroh/admin.token` inside the `backend-data` volume (mode `0600`). Read it
on the host and paste it into the web UI's token gate:

```bash
docker compose -f docker-compose.prod.yml exec backend cat /data/iroh/admin.token
```

To pin your own token instead of the generated one, set `BACKEND_ADMIN_TOKEN` in
`.env` before the first boot (it is never written to disk). The token is
bearer-equivalent to full owner authority over the node: anyone holding it can
create shares and issue tickets, so treat it like a password and put TLS in front
of `WEB_PORT` (mikr.us subdomains terminate HTTPS; for a bare IP deployment use a
reverse proxy or VPN).

## Operations

- **Upgrade:** `docker compose -f docker-compose.prod.yml pull && up -d`.
- **Rotate the admin token:** delete `/data/iroh/admin.token` and restart the backend (or
  set `BACKEND_ADMIN_TOKEN` in `.env`). Every client that stored the old token returns to
  the token gate.
- **Backups:** back up the `backend-data` volume (`/data/iroh`). It holds the SQLite stores,
  the synced blobs, and — after Story 64 — `secret.key`, the node's persistent identity.
  Losing `secret.key` means losing the node identity: issued tickets and entitlements that
  reference it stop matching and must be re-issued. `admin.token` lives there too — back it
  up with the volume, or be prepared to re-enter a fresh token in the UI.
- **HTTPS / domain:** mikr.us terminates HTTPS for its free subdomains; for your own domain
  put Cloudflare (or any reverse proxy) in front of `WEB_PORT`.
- **Logs:** `docker compose logs -f backend` (`RUST_LOG` controls verbosity).

## Troubleshooting

- Peers connect only via relay (slow): check that `IROH_BIND_PORT` matches the forwarded UDP
  port and that the host firewall allows UDP on it (`ss -ulpn | grep <port>` shows the
  listening socket).
- `bind_addr`/startup failure mentioning the port: something else already holds the pinned
  UDP port — `IROH_BIND_PORT` must be unique per host.
- Identity changed after a restart: the `backend-data` volume was recreated or `secret.key`
  deleted. Restore the volume from backup.

## Fast iteration (hot-patch)

A full loop through CI (test suite + image build + publish + pull) takes
~25-30 minutes. For development iteration there is a shortcut:

```
scripts/hot-patch.sh host-a          # one host
scripts/hot-patch.sh all               # every host in the private inventory
scripts/hot-patch.sh root@host:2222   # explicit target, no inventory needed
```

It builds `backend-rs` locally (seconds with a warm cargo cache), copies the
binary into the running backend container (`docker cp`, works on distroless),
restarts it and verifies `/api/nodeInfo` responds. The loop is ~2 minutes.

The binary is built for `x86_64-unknown-linux-musl` (fully static), so it runs
in any container regardless of the image's glibc — the loop does not break when
the runtime base moves (e.g. `cc-debian12` to `cc-debian13`). One-time toolchain
setup on the build machine:

```
rustup target add x86_64-unknown-linux-musl
# musl-gcc wrapper pointing at a user-local musl (see no-root musl installs);
# override the path with MUSL_CC if it is not ~/.local/bin/musl-gcc
```

`HOTPATCH_TARGET=gnu` switches to a libc-linked build (only works when the
container glibc is new enough). CI images stay the source of truth — re-run the
Ansible playbook after merging to restore the image build.

Host data is read from the private inventory (`<private-inventory>`,
override with `MIKRUS_INVENTORY`); nothing in this repository names a host.
