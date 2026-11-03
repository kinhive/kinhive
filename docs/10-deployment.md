# Deployment

How to run Kinhive in production on small self-hosted VPS hosts. Written for the
two-host setup used to exercise real peer-to-peer traffic, but a single host works the
same way.

## Topology

Each host runs the same stack from `docker-compose.prod.yml`:

- **backend** (`kinhive-backend`) — HTTP API plus the Iroh QUIC/UDP P2P endpoint. State lives on the
  `backend-data` named volume mounted at `/data`, with the event store, blob/doc stores and the
  node identity under `/data/iroh` (§ Data volume).
- **web** — static UI + `/api` reverse proxy to the backend on `127.0.0.1`.
- **proxy** (optional, Story 72) — Caddy answering the public web port with an
  HTTP basic-auth challenge and reverse-proxying to the web UI on loopback
  (owner-only web access).

All containers use `network_mode: host`. The Iroh endpoint must see raw UDP and the host's
IPv6 address to accept direct peer connections; Docker NAT would break both.

## Images

The stack runs **digest-pinned** images: `docker-compose.prod.yml` resolves
`KINHIVE_BACKEND_IMAGE` / `KINHIVE_WEB_IMAGE` from the environment and otherwise uses the pin
recorded in the file, so a host cannot quietly pick up a newer `:latest`. The pins are the
deployment record; this block repeats them so the docs and the deployment agree
(`bash scripts/check-image-pins.sh` fails while they differ):

```dotenv
KINHIVE_BACKEND_IMAGE=ghcr.io/baterja/kinhive-backend@sha256:78db9d85671051bc92d917a8f97b127b3e022285c8ba4c7d33b2f832110ecdab
KINHIVE_WEB_IMAGE=ghcr.io/baterja/kinhive-web@sha256:3278a5f36d0e25dd097d699cacf2407a58166cff28e16102cd3ea87d366fcade
```

The compose file's defaults are the **recorded release**: a manual `docker compose up -d` runs
exactly those digests. An Ansible-managed host gets the same two variables written into its
`.env` from whatever release the play deployed — always as a digest, never as a tag (the deploy
gate rejects a reference without `@sha256:`). `.env` is therefore the per-host record of the
running release, and re-running the playbook rewrites it from the compose pins.

CI builds both images in the `docker-build-and-compose-e2e` job and the `Docker Image
Publish` job (`.github/workflows/ci.yml`) pushes them to GHCR once the full test suite
passes. Master runs are batched: an external dispatcher triggers the workflow once master
has been quiet for 3h, so images for the newest master land up to 3h after the last merge
(check `gh run list --workflow CI --branch main` for the run covering the SHA you deploy).
The publish job writes `ghcr.io/<repository>-backend` and `ghcr.io/<repository>-web`
(`ghcr.io/kinhive/kinhive-backend` / `-web` here, distroless and node-slim respectively); the
pins above still name the `ghcr.io/baterja/kinhive-*` packages — the images the hosts
actually run. Move both pins to the new package once a master publish has produced it.

Never build these images on the target VPS — the Rust release build does not fit in 1 GB of RAM.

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

## Data volume

The backend persists everything under `/data/iroh`: the SQLite event store
(`tickets.sqlite3`), the mirror state, the Iroh blob/doc stores, `secret.key` (the node
identity) and `admin.token`. The compose file mounts **one** named volume at exactly that
path — `<project>_backend-data`, whose root holds the tree directly:

| Container path | Host path                                              | Content                     |
| -------------- | ------------------------------------------------------ | --------------------------- |
| `/data/iroh`   | `/var/lib/docker/volumes/<project>_backend-data/_data` | event store + node identity |
| `/data`        | container layer, reset when the container is recreated | nothing persistent          |

`<project>` is the compose project name, i.e. the name of the directory the compose file is
deployed from (`/opt/kinhive` → `kinhive_backend-data`). Keep deploying a host from the
directory it was first deployed from, or set `kinhive_dir` in the private inventory: a second
directory means a second compose project with its own empty volume (and the same ports).

Mounting the volume at the data directory itself — not at `/data` — is what keeps Docker from
layering a second volume on top: an image that declares `VOLUME ["/data/iroh"]` gets an
anonymous volume there unless a mount covers that exact path. A host deployed with the older
`backend-data:/data` mapping therefore keeps its state in an anonymous volume mounted at
`/data/iroh`; the state survives restarts but sits outside the named volume. The `kinhive`
role moves such a host once, before the recreated container starts:

1. it stops the stack,
2. copies the anonymous volume's tree onto the root of the named data volume,
3. verifies the copied `secret.key` checksum and fails the run on a mismatch.

The anonymous volume is left in place; delete it (`docker volume rm <id>`) once the host is
back up and its node id is unchanged. When both volumes already hold a `secret.key`, or the old
layout has no named volume mounted at `/data` to move the tree onto, the role refuses to guess
and fails the run. Leftovers from the old layout (an empty `iroh/` directory, test directories)
may stay on the volume root — the backend only reads the paths it owns.

The deploy gate (§ Deployment gate) enforces the shape: exactly one volume mounted at
`/data/iroh`, no anonymous volume anywhere in the container, and `secret.key` plus
`tickets.sqlite3` readable from the container's `/data/iroh`.

Back up the whole `<project>_backend-data` volume: it holds the node identity together with the
tickets and entitlements that reference it. Every deploy does this before it replaces the stack
(§ Releasing an image tag) — the archives land in `<kinhive_dir>/backups/`, which is on the host
and outside the volume.

## Port mapping (mikr.us example)

mikr.us VPSes share one public IPv4 across many hosts and forward per-user ports:
`10000+ID` = SSH, `20000+ID` and `30000+ID` forward **TCP and UDP**; five extra panel ports
are TCP-only. Each host also has its own public IPv6 (no NAT).

For a host with ID `123` on `srvNN.mikr.us`:

| Purpose                                    | Env var          | Value   | Public endpoint                     |
| ------------------------------------------ | ---------------- | ------- | ----------------------------------- |
| Iroh QUIC (UDP)                            | `IROH_BIND_PORT` | `20123` | `srvNN.mikr.us:20123` (UDP)         |
| Caddy login challenge + `/api` proxy (TCP) | `WEB_PORT`       | `30123` | `https://serwer-30123.mikrus.cloud` |
| Web UI (loopback only)                     | —                | `3000`  | proxied by Caddy; SSH-tunnel target |
| SSH                                        | —                | `10123` | `ssh root@srvNN.mikr.us -p10123`    |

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
(roles `base` → `docker` → `kinhive` → `proxy`), run **from your own machine —
not CI**. Run it from the `infra/` directory (`ansible.cfg` there sets
`roles_path`):

```bash
cd infra
ansible-playbook -i <private-inventory> playbooks/site.yml
```

The real inventory (hostnames, SSH ports, key paths) and the GHCR PAT live in a
private directory **outside git** — the repository only contains placeholder
values. Per-host ports derive from the `mikrus_id` variable (`IROH_BIND_PORT` =
`20000+ID`, public web port = `30000+ID`). The web UI binds loopback only; the
`proxy` role's Caddy takes the public web port behind a login challenge
(Story 72, below). The `base` role also installs and enables a
host firewall (`ufw`) that allows only SSH, `WEB_PORT` (TCP) and `IROH_BIND_PORT`
(UDP) — set `kinhive_firewall_enabled: false` for hosts that carry an external
firewall. The SSH allow covers the LOCAL sshd port
(`kinhive_sshd_listen_port`, `22` by default): on mikr.us the external
`kinhive_ssh_port` (`10000+ID`) is NAT'd to it. Double-check both values
before the first run. The
playbooks are idempotent: re-run them anytime; a second run reports no changes.

A run installs `docker-compose.prod.yml` with its digest pins and the deploy gate next to it,
migrates a shadowed data volume once (§ Data volume), backs the data volume up, recreates the
stack, finishes by running the gate (§ Deployment gate) and records the release it deployed with
the one it replaced (§ Releasing an image tag); the gate report and the record are printed in the
play output.

The deploy verify step also probes `/api/nodeInfo` on the loopback web port and
fails the play unless it answers `401` — this proves the web `/api` proxy reaches the
backend and the admin-token gate is on (`specs/web-infrastructure.md` §
"API Proxy", WEBPROXY-002). A deploy that leaves `/api` dead (`502`) or the gate
off (`200`) is rejected instead of passing silently. The `proxy` role
additionally verifies the perimeter: unauthenticated requests get a `401`
challenge and foreign-`Host` requests get their connection closed.

See `infra/README.md` for the layout and prerequisites.

## Releasing an image tag

A deploy can take a published tag instead of the recorded pins — `sha-<short>` from CI, `latest`,
a branch tag:

```bash
scripts/release.sh deploy sha-1a2b3c4            # every host in the private inventory
scripts/release.sh deploy sha-1a2b3c4 --limit host-a
```

That runs `playbooks/deploy.yml`, i.e. the same `kinhive` role as the full site play:

1. **Resolve.** Each host pulls `<repo>:<tag>` for both images and reads the digest the tag
   resolves to right now. The tag is the input; the digest is what the host gets pinned to. A tag
   that does not exist ends the play before anything changes.
2. **Plan.** `release-state.sh plan` compares the resolved digests with what the containers
   actually run. A host that already runs the release stops here: no backup, no recreate, no
   record change, so deploying the same tag twice changes nothing.
3. **Back up.** The `backend-data` volume is archived to `<kinhive_dir>/backups/` with the backend
   stopped and the volume mounted read-only, so a SQLite store is never copied mid-write. The
   play fails — and brings the backend back up untouched — when the archive cannot be written, is
   empty, or does not contain `secret.key`. `kinhive_backup_keep` keeps the newest archives
   (default 5).
4. **Deploy.** `.env` gets the resolved digest pins, `docker compose pull` and `up -d` recreate
   the stack, then the post-deploy checks run (both services running, web port accepting
   connections, Iroh UDP socket bound, `/api/nodeInfo` answering `401`).
5. **Gate.** `deploy-gate.sh` measures the running digests against the pins, the data volume
   shape, the relay set and the peer connection paths (§ Deployment gate); drift fails the play.
6. **Record.** `<kinhive_dir>/deploy-state.json` is written last, so it only ever names a release
   that passed its gates. It is a plain file in the deployment directory and survives a reboot:

   ```json
   {
   	"version": 1,
   	"current": {
   		"tag": "sha-1a2b3c4",
   		"backend_image": "ghcr.io/owner/kinhive-backend@sha256:…",
   		"web_image": "ghcr.io/owner/kinhive-web@sha256:…",
   		"deployed_at": "2026-11-03T12:15:03Z"
   	},
   	"previous": {
   		"tag": "sha-9f8e7d6",
   		"backend_image": "ghcr.io/owner/kinhive-backend@sha256:…",
   		"web_image": "ghcr.io/owner/kinhive-web@sha256:…",
   		"deployed_at": "2026-11-02T09:41:55Z"
   	},
   	"updated_at": "2026-11-03T12:15:03Z"
   }
   ```

   `previous` is the release the deploy replaced — the recorded one when it still matches what
   runs, the measured container digests otherwise (`"tag": null` on a host that predates the
   record).

A deploy without a tag (`playbooks/site.yml`, or `playbooks/deploy.yml` without
`-e kinhive_image_tag`) runs the digest pins recorded in the compose file and records them with
`"tag": null`. The image tag an operator can always re-enter is the one CI published, so
`gh run list --workflow CI --branch main` and the record together answer "which build is this".

## Rolling back

```bash
scripts/release.sh rollback      # redeploy the previous release on every host
scripts/release.sh status        # print what each host records
```

`playbooks/rollback.yml` reads `previous` from the record and runs the same path as a deploy:
backup, recreate, the post-deploy checks, the gate, a new record. It replays the **recorded
digests**, never the tag — a tag can be republished, a digest cannot. The record rotates with the
rollback, so a second `rollback` returns to the release you just left and the file always
describes what runs.

Rolling back to a specific older tag is an ordinary deploy of that tag:
`scripts/release.sh deploy sha-<older>`. A host with no record, or with no `previous` entry, fails
the rollback instead of guessing.

## Deployment gate

`scripts/deploy-gate.sh` measures the running stack and fails when it drifted from this
document. The `kinhive` role installs it next to the compose file and runs it at the end of
every deploy; the report lands in the play output and a non-zero exit fails the play. Run it by
hand (also after a `scripts/hot-patch.sh` deploy) with:

```bash
/opt/kinhive/deploy-gate.sh            # or --dir <deployment directory>
```

```
deploy gate — /opt/kinhive

gate           result detail
images         PASS  backend ghcr.io/baterja/kinhive-backend@sha256:78db…
images         PASS  web ghcr.io/baterja/kinhive-web@sha256:3278…
binary         PASS  kinhive-backend matches the pinned image (3f2a91c4e7bd)
data           PASS  /data/iroh is the named volume kinhive_backend-data; identity and event store present
relay          PASS  https://euc1-1.relay.n0.iroh.link./; no iroh-canary lines since start
connectionpath PASS  2 peer(s): 2 direct, 0 relay
```

| Gate             | Measures                                                                                                                                            |
| ---------------- | --------------------------------------------------------------------------------------------------------------------------------------------------- |
| `images`         | the digest the container runs against the pin in the compose file (a tag pin fails)                                                                 |
| `binary`         | the container's `kinhive-backend` against the pinned image's — `WARN` means a hot-patched build, so the digest no longer describes the running code |
| `data`           | § Data volume: one named volume at `/data/iroh`, no anonymous volume, state readable from the container                                             |
| `relay`          | `nodeInfo.relayUrl` is the production n0 relay set and no `iroh-canary` line appeared since the container started                                   |
| `connectionpath` | no known peer reports `connectionPath: unknown`; `SKIP` while no peer has joined                                                                    |

The gate only reads (`docker inspect`/`cp`/`logs` and the loopback API); it never restarts the
stack. `--only <gate[,gate]>` measures a subset — a diagnostic aid, not a deploy path.

The gate runs before the release record is written, so a host records only releases that passed
it (§ Releasing an image tag).

## First boot (manual reference)

The Ansible flow above automates these steps; they are listed for understanding
and for hosts where automation is not desired.

```bash
# on each host
git clone <this repo> && cd kinhive   # only for the compose file + docs
cp docker-compose.prod.yml /opt/kinhive/
cp scripts/deploy-gate.sh /opt/kinhive/
cd /opt/kinhive
echo "IROH_BIND_PORT=20123" > .env           # per-host values
echo "WEB_PORT=30123" >> .env
docker compose -f docker-compose.prod.yml pull    # pulls the pinned digests
docker compose -f docker-compose.prod.yml up -d
./deploy-gate.sh
```

The compose file carries the digest pins, so the manual flow needs no image variables. A pin
override in `.env` is only for a temporary rollback (§ Images).

Then create a share in the web UI on host A, generate a ticket, and redeem it from host B's
UI. Files sync directly between the two hosts over QUIC.

Manual setups serve the web UI directly on `WEB_PORT`; the Story 72 login
challenge is opt-in via the `proxy` compose profile, whose Caddyfile the
`proxy` Ansible role renders and validates.

The web server's bind address comes from `WEB_HOST`
(`specs/web-infrastructure.md` § "Bind Address", WEBHOST-001): unset binds
`127.0.0.1`, a set-but-empty value binds all interfaces. Compose passes `WEB_HOST`
through (`${WEB_HOST:-}`), so manual setups keep serving the web UI on every
interface; the Caddy topology (and the Ansible flow) sets `WEB_HOST=127.0.0.1` so
only the local `proxy` can reach the UI.

## Admin token

The control plane (`/api/*`) requires the node's admin token
(`specs/operator-auth.md`). On first boot the backend generates it at
`/data/iroh/admin.token` inside the `backend-data` volume (mode `0600`). Read it
on the host and paste it into the web UI's token gate:

```bash
docker compose -f docker-compose.prod.yml exec backend cat /data/iroh/admin.token
```

To pin your own token instead of the generated one, set `BACKEND_ADMIN_TOKEN` in
`.env` before the first boot. The Ansible flow does exactly that: it reads the
pinned token from `<private-secrets>/backend_admin_token_<host>` (chmod 600,
outside git) into the 0600 `.env`, and the `proxy` role injects the same value as
`Authorization: Bearer …` toward the web backend — behind the Caddy challenge the
owner never types it. The token is
bearer-equivalent to full owner authority over the node: anyone holding it can
create shares and issue tickets, so treat it like a password and put TLS in front
of `WEB_PORT` (mikr.us subdomains terminate HTTPS; for a bare IP deployment use a
reverse proxy or VPN).

## Owner-only web access (Story 72)

Both mikr.us hosts serve the web UI through Caddy (the `proxy` Ansible role):
the public port answers with an HTTP basic-auth challenge and proxies
authenticated traffic to the web UI on loopback, injecting the pinned admin
token toward the backend. Only the configured hostname is served — direct
IP/IPv6 access and any other `Host` header get the connection closed with no
response.

### How the owner logs in

Open `https://<host-name>/` (the host's mikr.us subdomain). The browser
challenges for user + password; enter the pair kept in the password manager.
The password is never stored on any host — only its bcrypt hash is. The
in-app admin-token gate stays behind the challenge as defense in depth. The UI
probes `/api` before prompting for that token
(`specs/web-infrastructure.md` § "Probe-First Auth Gate", WEBGATE-001): behind
the challenge the app starts without a token prompt and sends no `Authorization`
header of its own, and a stale stored token is dropped on the first `401`
instead of reload-looping (WEBGATE-002).

### Secrets (operator host, never in git)

| File under `<private-secrets>/` | Content                                |
| ------------------------------------ | -------------------------------------- |
| `web_basic_auth_user_<host>`         | login user (single line)               |
| `web_basic_auth_hash_<host>`         | bcrypt hash from `caddy hash-password` |
| `web_basic_auth_extra_<host>`        | extra logins (optional, below)         |
| `backend_admin_token_<host>`         | pinned admin token (§ Admin token)     |

`<host>` is the Ansible inventory hostname of the host. Generate the hash
without ever storing the password:

```bash
docker run --rm -it caddy:2.11.7-alpine caddy hash-password
```

### Extra logins (test accounts)

`web_basic_auth_extra_<host>` (optional) lists additional basic-auth logins,
one `<user> <bcrypt-hash>` line per user, same hash format as above. It exists
for disposable test logins on test hosts, e.g. letting someone click through
the UI during a demo. The proxy injects the same upstream admin token for
**every** login, so an extra login acts with full owner authority — never treat
it as a restricted account. Delete the line and re-run the playbook when the
demo is over.

### Access logs

The proxy logs every request as JSON to the container's stdout
(`docker logs <proxy>`): status, method, URI, client IP and `user_id` — the
basic-auth login that was used. Credential-bearing headers (`Authorization`,
`Cookie`, `Proxy-Authorization`, `Set-Cookie`) are stripped from the record, so
passwords never reach a log. Requests without credentials show up with status
`401` and no `user_id`.

### Rollout

Prerequisite: the web image must honor `WEB_HOST` so the web UI binds loopback
(Story 72 web slice, WEBHOST-001); the `kinhive` role writes
`WEB_HOST=127.0.0.1`, and an image built before that slice ignores the knob —
until it rolls out, the internal port is closed to the outside by the host
firewall only.

1. Create the three secret files per host (`chmod 600`) and keep the password in
   the password manager.
2. Set `proxy_public_hostname` (and any secret-path overrides) per host in the
   private inventory.
3. From `infra/`, run the playbook (above). The `proxy` role renders the 0600
   Caddyfile, validates it with `caddy validate`, starts the `proxy` compose
   profile and verifies the challenge (`401`) and the foreign-`Host` abort.
4. From outside the host, verify the perimeter:
   `curl https://<host-name>/api/activity -o /dev/null -w '%{http_code}'` → `401`;
   `http://<host-ip>:<web-port>/` → no response.
5. Owner verification (Story 72 AC3/AC11): log in on both hosts and confirm the
   dashboard loads.

### Rotating access

- Password: run `caddy hash-password` again, replace
  `web_basic_auth_hash_<host>`, re-run the playbook (Caddy reloads in place).
- Login user: replace `web_basic_auth_user_<host>`, re-run the playbook.
- Extra logins: add or remove `<user> <bcrypt-hash>` lines in
  `web_basic_auth_extra_<host>`, re-run the playbook.
- Admin token: replace `backend_admin_token_<host>`, re-run the playbook
  (rewrites `.env` and the Caddy injection file, restarting the stack).

### Break-glass access

If Caddy or the password is unavailable, the web UI is reachable through an SSH
tunnel to its loopback port (SSH is the authentication):

```bash
ssh -L 3000:127.0.0.1:3000 -p <ssh-port> root@<host-ip>
# then open http://127.0.0.1:3000/
```

The in-app admin-token gate still applies on that path — the pinned token lives
in `<private-secrets>/backend_admin_token_<host>`.

## Operations

- **Upgrade:** run the playbook (§ Automated deployment) — it pulls the recorded pins, migrates
  a shadowed data volume, backs the data volume up, recreates the stack, runs the deploy gate and
  records the release. By hand: `docker compose -f docker-compose.prod.yml pull && docker compose
-f docker-compose.prod.yml up -d` (add `--profile proxy` to also pull/refresh Caddy), then
  `./deploy-gate.sh` — the by-hand path writes no backup and no record.
- **Roll back an image:** `scripts/release.sh rollback` (§ Rolling back) redeploys the release the
  host recorded as previous, with the same backup and gate as a deploy. To pin a specific older
  release, deploy its tag (`scripts/release.sh deploy sha-<older>`); on a manual setup put the
  older digest in `KINHIVE_BACKEND_IMAGE` / `KINHIVE_WEB_IMAGE` in `.env` and recreate the stack,
  then move the pin in `docker-compose.prod.yml` and the § Images block — the next playbook run
  rewrites `.env` from the compose pins.
- **Rotate the admin token:** replace `<private-secrets>/backend_admin_token_<host>`
  and re-run the playbook (Ansible flow). On manual setups: delete
  `/data/iroh/admin.token` and restart the backend (or
  set `BACKEND_ADMIN_TOKEN` in `.env`). Every client that stored the old token returns to
  the token gate.
- **Backups:** back up the whole `<project>_backend-data` volume (`/data/iroh` inside it). It holds
  the SQLite stores, the synced blobs, and `secret.key`, the node's persistent identity.
  Losing `secret.key` means losing the node identity: issued tickets and entitlements that
  reference it stop matching and must be re-issued. `admin.token` lives there too — back it
  up with the volume, or be prepared to re-enter a fresh token in the UI.
- **HTTPS / domain:** mikr.us terminates HTTPS for its free subdomains and forwards to the
  pool port, which the `proxy` role serves behind a login challenge (Story 72); for your
  own domain put Cloudflare (or any reverse proxy) in front of `WEB_PORT`.
- **Logs:** `docker compose logs -f backend` (`RUST_LOG` controls verbosity). Caddy logs
  to stdout too: `docker compose logs -f proxy`.

## Troubleshooting

- Peers connect only via relay (slow): check that `IROH_BIND_PORT` matches the forwarded UDP
  port and that the host firewall allows UDP on it (`ss -ulpn | grep <port>` shows the
  listening socket).
- `bind_addr`/startup failure mentioning the port: something else already holds the pinned
  UDP port — `IROH_BIND_PORT` must be unique per host.
- Identity changed after a restart: the `backend-data` volume was recreated or `secret.key`
  deleted. Restore the volume from backup. If `./deploy-gate.sh` reports an anonymous volume
  mounted at `/data/iroh`, the state is still in that volume — move it over (§ Data volume)
  before deleting anything.
- `docker compose up` reports `address already in use` (or the gate finds no container): the
  compose project name comes from the directory, so a second directory starts a second stack.
  Deploy from the directory the host was first deployed from, or set `kinhive_dir` in the
  private inventory (§ Data volume).
- Deploy gate reports `images FAIL`: the pin and the running digest disagree (a `:latest` pull,
  a locally built image, or an override that is not a digest). Pull the pinned reference and
  re-run; `binary WARN` is the hot-patch case — re-run the playbook to restore the image build.
- No login prompt (or an empty reply) on the public port: the `proxy` service is not
  running, or its Caddyfile host matcher does not match the `Host` header the mikr.us edge
  forwards. Check `docker compose logs proxy`; if the loopback probe passes but the outside
  check gets no response, set `proxy_public_hostname` to the hostname in the browser URL.
- Login accepted but the dashboard never loads: the injected admin token and the backend
  disagree (secret file and `.env` out of sync) — re-run the playbook.

## Fast iteration (hot-patch)

A full loop through CI (test suite + image build + publish + pull) takes
~25-30 minutes. For development iteration there is a shortcut:

```
scripts/hot-patch.sh host-a          # one host
scripts/hot-patch.sh all               # every host in the private inventory
scripts/hot-patch.sh root@host:2222   # explicit target, no inventory needed
```

It builds `kinhive-backend` locally (seconds with a warm cargo cache), copies the
binary into the running backend container at the path its `CMD` names (`docker cp`,
works on distroless), restarts it and verifies `/api/nodeInfo` responds. The loop is
~2 minutes.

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
