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
hole punching or relaying. Keep `BACKEND_STATS_PORT` at its default (`46815`) and firewalled —
the web server reaches it over loopback.

IPv6: both hosts have their own public IPv6, so peer connections can also go IPv6-to-IPv6
directly (no port forwarding involved).

## First boot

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

## Operations

- **Upgrade:** `docker compose -f docker-compose.prod.yml pull && up -d`.
- **Backups:** back up the `backend-data` volume (`/data/iroh`). It holds the SQLite stores,
  the synced blobs, and — after Story 64 — `secret.key`, the node's persistent identity.
  Losing `secret.key` means losing the node identity: issued tickets and entitlements that
  reference it stop matching and must be re-issued.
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
