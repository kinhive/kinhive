# Deployment

How to run Kinhive in production on small self-hosted VPS hosts. Written for the two-host setup used to exercise real peer-to-peer traffic, but a single host works the same way.

For a Synology NAS (`Container Manager`) with a read-only source folder, see `11-synology-deployment.md`; that guide reuses the compose file and the owner-only access setup described here.

## Contents

- [Topology](#topology)
- [Images](#images)
- [Host requirements](#host-requirements)
- [Data volume](#data-volume)
- [Port mapping (mikr.us example)](#port-mapping-mikrus-example)
- [Delegated Auth (Reverse-Proxy Integration Contract)](#delegated-auth-reverse-proxy-integration-contract)
- [Live direct-path gate](#live-direct-path-gate)
- [Automated deployment with Ansible (recommended)](#automated-deployment-with-ansible-recommended)
- [Releasing images](#releasing-images)
- [Rolling back](#rolling-back)
- [Deployment gate](#deployment-gate)
- [First boot (manual reference)](#first-boot-manual-reference)
- [Admin token](#admin-token)
- [Owner-only web access (Story 72)](#owner-only-web-access-story-72)
- [Operations](#operations)
- [Troubleshooting](#troubleshooting)
- [Fast iteration (hot-patch)](#fast-iteration-hot-patch)

## Topology

Each host runs the same stack from `docker-compose.prod.yml`:

- **backend** (`kinhive-backend`) — HTTP API plus the Iroh QUIC/UDP P2P endpoint. State lives on the `backend-data` named volume mounted at `/data`, with the event store, blob/doc stores and the node identity under `/data/iroh` (§ Data volume).
- **web** — static UI + `/api` reverse proxy to the backend over the compose network.
- **proxy** (optional, Story 72) — Caddy answering the public web port with an HTTP basic-auth challenge and reverse-proxying to the web UI's published loopback port (owner-only web access).

`backend` and `web` share the `kinhive-net` bridge network (`specs/deployment-security.md` § "Network Perimeter"). The HTTP control plane is reachable from the web container only, while the Iroh UDP port stays published 1:1 for peers:

```mermaid
flowchart LR
    peer["remote peers"] -->|"UDP IROH_BIND_PORT"| backend
    subgraph host["host"]
        perimeter["perimeter proxy (Caddy)"] -->|"loopback WEB_PORT"| web
        subgraph net["kinhive-net (bridge, IPv6)"]
            web -->|"backend:46815, not published"| backend
        end
    end
```

### Network perimeter

- The API (`BACKEND_STATS_PORT`, default `46815`) is reachable only from the `web` container: it listens on `::` inside the container network and is never published on the host, so `ss -tln` shows no listener for it and a container outside `kinhive-net` has no route to it.
- The Iroh QUIC port is published 1:1 (`IROH_BIND_PORT`, UDP). The sync plane must stay directly reachable, and the pinned port means peers do not need hole punching (`specs/endpoint-runtime.md` § "UDP Bind Port Pinning").
- The web UI publishes `WEB_PORT` on `WEB_PUBLISH_HOST` (`127.0.0.1` in the Ansible flow), so the perimeter proxy or an SSH tunnel reaches it and nothing else does. Set `WEB_PUBLISH_HOST=` (empty) in `.env` to publish on every interface on a host without a proxy.

The network enables IPv6 with fixed subnets (`KINHIVE_NET_V4_SUBNET` / `KINHIVE_NET_V4_GATEWAY`, `KINHIVE_NET_V6_SUBNET` / `KINHIVE_NET_V6_GATEWAY`). The direct IPv6 QUIC path — the majority of transfer traffic on this setup — only survives if Docker can forward the pinned UDP port over IPv6, which needs that explicit config; without it peers fall back to relays. Override the subnets in `.env` when the defaults overlap the host's own addressing.

If the live measurement (§ Live direct-path gate) shows the direct path degrading, the documented fallback is host networking with the API left on its loopback default: remove `networks:`/`ports:`, set `network_mode: host` on `backend` and `web`, and unset `BACKEND_STATS_HOST` (the binary then binds `127.0.0.1,::1`; `specs/operator-auth.md` § "Network Binding"). The delegated-auth contract and the firewall defaults are unchanged by that fallback.

## Images

The stack runs the **published `latest` images**: `docker-compose.prod.yml` resolves `KINHIVE_BACKEND_IMAGE` / `KINHIVE_WEB_IMAGE` from the environment and otherwise pulls `ghcr.io/kinhive/kinhive-backend:latest` / `-web:latest`. The repository records no release digests, so a release is a deploy, not a commit.

A deploy resolves the tag to a digest on each host and writes the two digest references into the deployment's `.env`:

```dotenv
KINHIVE_BACKEND_IMAGE=ghcr.io/kinhive/kinhive-backend@sha256:…
KINHIVE_WEB_IMAGE=ghcr.io/kinhive/kinhive-web@sha256:…
```

That file is the per-host record of the running release: a `docker compose up -d` or a container recreate uses it, so the stack keeps running the release the host recorded even after `latest` moves. Following `latest` means running a deploy (§ Releasing images). `deploy-state.json` (§ Releasing images) keeps the same pair with the tag and timestamps, and the deploy gate defaults to the `.env` value and falls back to that record when `.env` has none.

The one digest reference left in the compose file is the third-party `caddy` base image. It is a version pin for the perimeter proxy, not a Kinhive release: nothing about a release moves it, and upgrading Caddy is its own deliberate edit.

CI builds both images in the docker leg of the `heavy-suite` job (`heavy-suite (docker)` in a run's job list) and publishes them to GHCR under `sha-<short sha>` as it builds; the `Docker Image Publish` job (`.github/workflows/ci.yml`) promotes that manifest to `latest` and the branch tag once the full test suite passes. Master runs are batched: an external dispatcher triggers the workflow once master has been quiet for 3h, so images for the newest master land up to 3h after the last merge (check `gh run list --workflow CI --branch main` for the run covering the SHA you deploy). Both jobs write `ghcr.io/<repository>-backend` and `ghcr.io/<repository>-web` (`ghcr.io/kinhive/kinhive-backend` / `-web` here).

Both published images are minimal: the backend runs on `gcr.io/distroless/cc-debian13:nonroot`, the web server on `gcr.io/distroless/nodejs26-debian13:nonroot` — no shell, no package manager, no setuid binary. The web image's entrypoint is `/nodejs/bin/node`, so the compose `command:` is the script path alone; the healthcheck names no base-specific path and probes `${KINHIVE_WEB_PROBE:-/proc/1/exe}` instead, because `/nodejs/bin/node` exists only on the distroless base while a `node:26-slim` image carries node at `/usr/local/bin/node`, and PID 1 is the web server's own node on either. There is no shell in the distroless image to expand a command string, so the probe is exec-form, and a `docker exec` into either container needs a binary that exists in the image, not `sh`. Both production services also run on a read-only root filesystem with a 64 MiB `/tmp` tmpfs (`specs/deployment-security.md` § "Container Surface", CONTAINER-003), so a deploy replaces the image instead of writing into a container (§ Fast iteration). Each Dockerfile also carries a `runtime-dev` flavor (`node:26-slim`, `cc-debian13:debug-nonroot`) that the compose-e2e rig and the tests build; `scripts/smoke-prod-images.sh` builds and boots the **production** pair, because a dev-flavor run cannot see a missing file in the minimal image.

Never build these images on the target VPS — the Rust release build does not fit in 1 GB of RAM.

GHCR packages are **private by default**. On each host either log in:

```bash
docker login ghcr.io -u <github-user> -p <PAT with read:packages>
```

or make both packages public (package settings → Change visibility) and skip auth.

## Host requirements

- 1 vCPU / 1 GB RAM runs the stack comfortably (backend + web ≈ 300–500 MiB total).
- Disk: images ≈ 1 GB; the rest is sync data (blobs + shared files) in the `backend-data` volume. Size it to the data you actually sync.
- A deploy needs free space for **a second copy of the data volume** on the filesystem that holds the backups (`<kinhive_dir>/backups` unless `kinhive_backup_dir` says otherwise), because the pre-deploy archive is written there. A host without it refuses the deploy before it stops the backend (§ Releasing images).
- Linux with Docker (any distro the host offers).

## Data volume

The backend persists everything under `/data/iroh`: the SQLite event store (`tickets.sqlite3`), the mirror state, the Iroh blob/doc stores, `secret.key` (the node identity) and `admin.token`. The compose file mounts **one** named volume at exactly that path — `<project>_backend-data`, whose root holds the tree directly:

| Container path | Host path                                              | Content                     |
| -------------- | ------------------------------------------------------ | --------------------------- |
| `/data/iroh`   | `/var/lib/docker/volumes/<project>_backend-data/_data` | event store + node identity |
| `/data`        | container layer, reset when the container is recreated | nothing persistent          |

`<project>` is the compose project name, i.e. the name of the directory the compose file is deployed from (`/opt/kinhive` → `kinhive_backend-data`). Keep deploying a host from the directory it was first deployed from, or set `kinhive_dir` in the private inventory: a second directory means a second compose project with its own empty volume (and the same ports).

Mounting the volume at the data directory itself — not at `/data` — is what keeps Docker from layering a second volume on top: an image that declares `VOLUME ["/data/iroh"]` gets an anonymous volume there unless a mount covers that exact path. A host deployed with the older `backend-data:/data` mapping therefore keeps its state in an anonymous volume mounted at `/data/iroh`; the state survives restarts but sits outside the named volume. The `kinhive` role moves such a host once, before the recreated container starts:

1. it stops the stack,
2. copies the anonymous volume's tree onto the root of the named data volume,
3. verifies the copied `secret.key` checksum and fails the run on a mismatch.

The anonymous volume is left in place; delete it (`docker volume rm <id>`) once the host is back up and its node id is unchanged. When both volumes already hold a `secret.key`, or the old layout has no named volume mounted at `/data` to move the tree onto, the role refuses to guess and fails the run. Leftovers from the old layout (an empty `iroh/` directory, test directories) may stay on the volume root — the backend only reads the paths it owns.

The deploy gate (§ Deployment gate) enforces the shape: exactly one volume mounted at `/data/iroh`, no anonymous volume anywhere in the container, and `secret.key` plus `tickets.sqlite3` readable from the container's `/data/iroh`.

### Ownership

The backend runs as a non-zero uid (`specs/deployment-security.md` § "Container Runtime Identity"): 65532 from the distroless `nonroot` base, or whatever `KINHIVE_BACKEND_UID` in the deployment's `.env` sets. The web server uses the same uid (`KINHIVE_WEB_UID`, default 65532) but mounts nothing. The tree on the volume therefore has to be writable by that uid. Docker creates a fresh named volume root-owned, and a volume written by an earlier release holds a root-owned tree — `admin.token` is mode `0600` and `tickets.sqlite3` is opened for write, so a handover that only fixed the volume root would not boot. The `kinhive` role reconciles it before it starts the stack:

1. it asks compose for the volume name (`docker compose config`), so a deployment directory that was renamed keeps pointing at the volume the project actually uses;
2. it walks the tree from a throwaway root container (`find /data ! -user <uid> -print -quit`), which also creates the volume on a first deploy;
3. only when an entry belongs to another uid does it `chown -R` the tree to the backend uid.

A converged host reports no change, and the walk is a read-only pass over the tree. Changing `KINHIVE_BACKEND_UID` re-owns the tree on the next deploy, so the backend's own writes then carry the new uid. Give the same treatment to any other host directory the backend has to write.

Back up the whole `<project>_backend-data` volume: it holds the node identity together with the tickets and entitlements that reference it. Every deploy does this before it replaces the stack (§ Releasing images) — the archives land in `<kinhive_dir>/backups/`, which is on the host and outside the volume. The archive is streamed through a throwaway container, so it runs with `--log-driver none`: the default `json-file` driver would keep a second copy of the archive in `/var/lib/docker/containers/<id>/<id>-json.log` and double the disk the backup needs.

### Moving an existing host to a new deployment directory

The compose project name is the directory name, so moving `/opt/<old>` to `/opt/kinhive` creates a new project, a new `<project>_backend-data` volume and new containers — all empty. The `kinhive` role cannot move such a host by itself: it inspects the backend through the compose file in `kinhive_dir`, and that project has no container before its first `up`.

Move the state by hand, one host at a time, with the other peer serving:

1. Stop the old stack including the proxy profile: `cd /opt/<old> && docker compose -f docker-compose.prod.yml --profile proxy down`.
2. Find the volume that holds the identity — on the pre-rename layout the state sits in an anonymous volume mounted at `/data/iroh`, not in the named volume: `docker inspect <old-backend> --format '{{range .Mounts}}{{.Type}} {{.Name}} -> {{.Destination}}{{"\n"}}{{end}}'`.
3. Create the target volume and copy the tree into it, then compare the identities: `docker volume create kinhive_backend-data` `docker run --rm --log-driver none -v <source-volume>:/from:ro -v kinhive_backend-data:/to alpine:3 sh -c 'cp -a /from/. /to/'` `docker run --rm --log-driver none -v <source-volume>:/from:ro -v kinhive_backend-data:/to alpine:3 sha256sum /from/secret.key /to/secret.key`
4. Run the playbook for that host. Its pre-deploy backup archives the new volume, the stack starts on the migrated tree, and the proxy probe must answer 401.
5. Compare `/api/nodeInfo`'s `nodeId` with the value the host reported before the move, then delete the old anonymous volume. Keep the old directory, images and named volume until the second host is moved and the two-host share → invite → redeem → sync → delete test passes; they are the rollback.
6. Share roots recorded under `/data/<name>` inside the old named volume do not follow the state tree. After the move those shares point at paths the container no longer has: copy the directories to a host path and recreate the shares, or remove the records.

## Port mapping (mikr.us example)

mikr.us VPSes share one public IPv4 across many hosts and forward per-user ports: `10000+ID` = SSH, `20000+ID` and `30000+ID` forward **TCP and UDP**; five extra panel ports are TCP-only. Each host also has its own public IPv6 (no NAT).

For a host with ID `123` on `srvNN.mikr.us`:

| Purpose                                    | Env var          | Value   | Public endpoint                     |
| ------------------------------------------ | ---------------- | ------- | ----------------------------------- |
| Iroh QUIC (UDP)                            | `IROH_BIND_PORT` | `20123` | `srvNN.mikr.us:20123` (UDP)         |
| Caddy login challenge + `/api` proxy (TCP) | `WEB_PORT`       | `30123` | `https://serwer-30123.mikrus.cloud` |
| Web UI (published on loopback)             | `WEB_PORT`       | `3000`  | proxied by Caddy; SSH-tunnel target |
| SSH                                        | —                | `10123` | `ssh root@srvNN.mikr.us -p10123`    |

`IROH_BIND_PORT` pins the QUIC/UDP socket to the forwarded port (see `specs/endpoint-runtime.md` § "UDP Bind Port Pinning") so peers connect directly instead of hole punching or relaying. `BACKEND_STATS_PORT` stays at its default (`46815`) and is reachable from inside `kinhive-net` only: the backend publishes no TCP port, so nothing on the host or on the network can open it, and every `/api` route additionally requires the admin token (`specs/operator-auth.md`). Reach the API on a host through the container (`docker compose exec backend …`) or through the web UI — there is no host port to curl.

IPv6: both hosts have their own public IPv6, so peer connections can also go IPv6-to-IPv6 directly (no port forwarding involved).

## Delegated Auth (Reverse-Proxy Integration Contract)

The app performs **no user authentication** by default: there are no accounts, sessions or login flow, and the backend trusts its network perimeter (§ Network perimeter). The only HTTP credential is the node's admin token, which every `/api/*` route requires (`specs/operator-auth.md`). Authentication of people is delegated to whatever sits in front of `WEB_PORT` — the contract below says what that component owes the deployment.

### Postures

| Posture             | Who authenticates                                                                 | What reaches `WEB_PORT`            |
| ------------------- | --------------------------------------------------------------------------------- | ---------------------------------- |
| External auth proxy | nginx `auth_request`, traefik `ForwardAuth`, or the shipped Caddy login challenge | the proxy only, on loopback        |
| LAN-only            | the network itself                                                                | hosts on the LAN, no proxy in path |

TLS termination and rate limiting are the proxy's (or the hosting provider's) job; the app assumes both are in place. Neither replaces the admin-token gate: behind the shipped Caddy the owner authenticates once and Caddy injects the pinned token upstream.

### Header contract

`packages/web/src/server.mts` forwards request headers to the backend verbatim, so a client that can reach `WEB_PORT` can supply any header. The proxy therefore owns header hygiene:

| The proxy must set              | The proxy must strip from the client request first |
| ------------------------------- | -------------------------------------------------- |
| `X-Forwarded-Proto`             | `X-Forwarded-User`                                 |
| `X-Forwarded-For`               | `Remote-User`                                      |
| `X-Forwarded-Host`              | `X-Auth-*` (every header of that family)           |
| `X-Forwarded-User` (after auth) |                                                    |

The app never reads these headers for an authorization decision — they are operator signals for the proxy and its access log.

### Firewall behavior

The Ansible `base` role applies default-deny inbound with allows for SSH, the web port (TCP) and the Iroh QUIC port (UDP). Docker publishes container ports through its own iptables chains, which accept traffic ahead of ufw's INPUT chain, so **Docker-published ports bypass ufw**: the compose `ports:` declarations are the authoritative allow-list of the deployment, and the ufw rules guard host-level listeners (the perimeter proxy's public port, sshd). See `specs/deployment-security.md` § "Firewall Defaults".

## Live direct-path gate

The bridge topology must not push peers onto relays. Before it serves real traffic, run the two-host measurement used for the original deployment: create a share on host A, mint an invite, redeem it from host B, transfer a representative payload, then read the per-source byte counters and confirm direct traffic dominates relay traffic. A regression to relay-only blocks the rollout and selects the fallback in § Network perimeter. The deploy gate's `connectionpath` measurement reports each peer's path on every later deploy.

**Read the counters on `DOCKER-USER`, not `INPUT`.** The backend publishes its Iroh UDP port from a bridge network, so Docker DNATs that traffic in `nat/PREROUTING` and it traverses `FORWARD`/`DOCKER-USER` — the host's `INPUT` chain never sees a byte, and a rule inserted there reports zero on a perfectly healthy direct transfer. `DOCKER-USER` is the first chain in `FORWARD`, so a per-source rule there counts exactly the traffic the container receives:

```bash
# On the RECEIVING host, for each peer address and each relay address:
iptables  -I DOCKER-USER -s <address> -j ACCEPT
ip6tables -I DOCKER-USER -s <address> -j ACCEPT
iptables  -L DOCKER-USER -v -n -x     # packets/bytes per rule, before and after the transfer
ip6tables -L DOCKER-USER -v -n -x
# then delete every rule added, in the same run
```

Both families must be measured, and a single transfer only exercises the family the path actually uses. To prove IPv4 separately, drop the peer's IPv6 source (`ip6tables -I DOCKER-USER -s <peer-v6> -j DROP`) for the duration of a second transfer and read the IPv4 rules; a healthy deployment carries the bulk on the peer's own address in both rounds with only kilobytes on the relay addresses. Delete the DROP with the rest.

`connectionPath` is advisory — an idle connection reads `unknown` and iroh has reported `unknown` during active transfers — so it never decides the gate on its own.

## Automated deployment with Ansible (recommended)

Host setup and stack deployment are automated with the Ansible code in `infra/` (roles `base` → `docker` → `kinhive` → `proxy`), run **from your own machine — not CI**. Run it from the `infra/` directory (`ansible.cfg` there sets `roles_path`):

```bash
cd infra
ansible-playbook -i <private-inventory> playbooks/site.yml
```

The real inventory (hostnames, SSH ports, key paths) and the GHCR PAT live in a private directory **outside git** — the repository only contains placeholder values. Per-host ports derive from the `mikrus_id` variable (`IROH_BIND_PORT` = `20000+ID`, public web port = `30000+ID`). The web container serves the UI inside `kinhive-net` and publishes it on loopback; the `proxy` role's Caddy takes the public web port behind a login challenge (Story 72, below). The `base` role also installs and enables a host firewall (`ufw`) that allows only SSH, `WEB_PORT` (TCP) and `IROH_BIND_PORT` (UDP); Docker-published ports bypass ufw, so the compose `ports:` list is the deployment's authoritative allow-list and the ufw rules guard the host-level listeners. Set `kinhive_firewall_enabled: false` for hosts that carry an external firewall. The SSH allow covers the LOCAL sshd port (`kinhive_sshd_listen_port`, `22` by default): on mikr.us the external `kinhive_ssh_port` (`10000+ID`) is NAT'd to it. Double-check both values before the first run. The playbooks are idempotent: re-run them anytime; a second run reports no changes.

A run installs `docker-compose.prod.yml` (whose image defaults are the published `:latest` tags) and the deploy gate next to it, migrates a shadowed data volume once (§ Data volume), backs the data volume up, recreates the stack, finishes by running the gate (§ Deployment gate) and records the release it deployed with the one it replaced (§ Releasing images); the gate report and the record are printed in the play output.

The deploy verify step also probes `/api/nodeInfo` on the loopback web port and fails the play unless it answers `401` — this proves the web `/api` proxy reaches the backend and the admin-token gate is on (`specs/web-infrastructure.md` § "API Proxy", WEBPROXY-002). A deploy that leaves `/api` dead (`502`) or the gate off (`200`) is rejected instead of passing silently. The `proxy` role additionally verifies the perimeter: unauthenticated requests get a `401` challenge and foreign-`Host` requests get their connection closed.

See `infra/README.md` for the layout and prerequisites.

## Releasing images

A release deploys a published image tag. `scripts/release.sh deploy` with no tag deploys `latest` — the newest images CI promoted — and that is the normal release:

```bash
scripts/release.sh deploy                 # latest, every host in the private inventory
scripts/release.sh deploy sha-1a2b3c4     # pin one published build instead
scripts/release.sh deploy --limit host-a  # a subset of the inventory
scripts/release.sh deploy sha-1a2b3c4 --check   # preview: resolve and print, change nothing
```

`--check` (deploy and rollback) is a preview. The play still logs in, resolves the tag to digests on each host and prints the plan, then ends that host before the backup, the recreate and the record — so the host keeps running exactly what it ran, `deploy-state.json` is not touched and no archive is written. A tag that cannot be resolved still fails the play: the preview answers what the release would be, or why it cannot be.

The tag is the input; the digest it resolves to is what the host records. `deploy` runs `playbooks/deploy.yml`, i.e. the same `kinhive` role as the full site play (which also defaults to `latest`):

1. **Resolve.** Each host pulls `<repo>:<tag>` for both images and reads the digest the tag resolves to right now. A tag that does not exist ends the play before anything changes.
2. **Plan.** `release-state.sh plan` compares the resolved digests with what the containers actually run. A host that already runs the release stops here: no backup and no recreate, so deploying the same release twice changes nothing. The record is still written — unchanged when it already names that release, corrected when it names a different one, so a deploy that failed before its own record is repaired by the next deploy instead of leaving a false one behind.
3. **Back up.** The `backend-data` volume is archived to `<kinhive_dir>/backups/` with the backend stopped and the volume mounted read-only, so a SQLite store is never copied mid-write. The play fails — and brings the backend back up untouched — when the archive cannot be written, is empty, or does not contain `secret.key`. Before the backend is stopped, the backup pre-flights the space: an archive needs the volume's own size again plus a 10% margin on the filesystem that holds the backup directory, and a host without it aborts with the numbers rather than halfway through the archive:

   ```
   release-state: not enough space for the pre-deploy backup: need 1.9 GB (1.8 GB volume plus a
   10% margin), have 1.2 GB free on /dev/mapper/… (/). The backend was not stopped and nothing
   was replaced; free 700.0 MB on that filesystem, or point kinhive_backup_dir at one with room
   (docs/10-deployment.md § Releasing images)
   ```

   A deploy therefore needs **free space for a second copy of the data volume** on the filesystem holding `kinhive_backup_dir` (`<kinhive_dir>/backups` by default). Point it at a larger filesystem when the data volume has grown to fill the root — the pre-flight and the retention rule both measure that filesystem, not the deployment directory's.

   The number of archives kept is bounded by the space there is, not only by `kinhive_backup_keep`: the deploy retains `min(kinhive_backup_keep, floor(free / volume size))`, never fewer than one, and prints what it chose and what it pruned:

   ```
   release-state: backup retention: keeping the newest 2 of at most 5 archives (1.8 GB volume, 4.0 GB free on /dev/mapper/…)
   release-state: pruned backend-data-20261031T041500Z.tar.gz
   release-state: backed up kinhive_backend-data to …/backups/backend-data-20261113T121503Z.tar.gz (41 files, 1.8G)
   release-state: 2 archive(s) kept in …/backups (limit 2, 1 pruned)
   ```

   `kinhive_backup_keep` stays the ceiling; the rule only lowers it. Archives beyond the bound are pruned **before** the new archive is written, so a host that fits exactly one archive keeps deploying — each deploy replaces the previous archive instead of filling the disk. A host that fits none aborts at the pre-flight, before anything is stopped.

4. **Deploy.** `.env` gets the resolved digest references, `docker compose pull` and `up -d` recreate the stack, then the post-deploy checks run (both services running, web port accepting connections, Iroh UDP socket bound, `/api/nodeInfo` answering `401`).
5. **Gate.** `deploy-gate.sh` measures the running digests against the `.env` record, the data volume shape, the relay set and the peer connection paths (§ Deployment gate); drift fails the play.
6. **Record.** `<kinhive_dir>/deploy-state.json` is written last, so it only ever names a release that passed its gates. It is a plain file in the deployment directory and survives a reboot:

   ```json
   {
   	"version": 1,
   	"current": {
   		"tag": "latest",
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

   `previous` is the release the deploy replaced — the recorded one when it still matches what runs, the measured container digests otherwise (`"tag": null` on a host that predates the record).

   `current.deployed_at` is when that release was recorded. A skip plan that corrects a record stamps the repair's own time: it cannot know when the build it found running really went live, and it never reuses the timestamp of the release the record used to name.

Deploying `latest` again after CI promotes a new batch moves the hosts forward; no repository change is involved, and `scripts/release.sh status` (backed by the same record) answers which build each host actually runs. A build promoted as `sha-<short>` can still be deployed or rolled back to by name as long as GHCR keeps the tag.

On a manual stack the same record is written by the helper instead of a play:

```bash
./release-state.sh pin --dir /opt/kinhive \
    --backend-repo ghcr.io/kinhive/kinhive-backend \
    --web-repo ghcr.io/kinhive/kinhive-web            # --tag sha-<short> to pin a build
```

## Rolling back

```bash
scripts/release.sh rollback      # redeploy the previous release on every host
scripts/release.sh status        # print what each host records
```

`playbooks/rollback.yml` reads `previous` from the record and runs the same path as a deploy: backup, recreate, the post-deploy checks, the gate, a new record. It replays the **recorded digests**, never the tag — a tag can be republished, a digest cannot. The record rotates with the rollback, so a second `rollback` returns to the release you just left and the file always describes what runs.

Rolling back to a specific older tag is an ordinary deploy of that tag: `scripts/release.sh deploy sha-<older>`. A host with no record, or with no `previous` entry, fails the rollback instead of guessing.

## Deployment gate

`scripts/deploy-gate.sh` measures the running stack and fails when it drifted from this document. The `kinhive` role installs it next to the compose file and runs it at the end of every deploy; the report lands in the play output and a non-zero exit fails the play. Run it by hand (also after a `scripts/hot-patch.sh` deploy) with:

```bash
/opt/kinhive/deploy-gate.sh            # or --dir <deployment directory>
```

```
deploy gate — /opt/kinhive

gate           result detail
images         PASS backend ghcr.io/kinhive/kinhive-backend@sha256:… (recorded in .env)
images         PASS web ghcr.io/kinhive/kinhive-web@sha256:… (recorded in .env)
binary         PASS kinhive-backend matches the recorded image (3f2a91c4e7bd)
data           PASS /data/iroh is the named volume kinhive_backend-data; identity and event store present
relay          PASS https://euc1-1.relay.n0.iroh.link./; no iroh-canary lines since start
connectionpath WARN 2 peer(s): 1 direct, 0 relay, 1 unknown; syncState completed=1, idle=1
```

| Gate             | Measures                                                                                                                                                                                                           |
| ---------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `images`         | the reference the container runs against the one the host recorded in `.env` (or in `deploy-state.json` when `.env` has none): a release digest or the image ID a hot-patch built; a tag or a missing record fails |
| `binary`         | the container's `kinhive-backend` against the recorded image's — a hot-patch records an image that contains the binary, so a difference means the container is not the image the host recorded                     |
| `data`           | § Data volume: one named volume at `/data/iroh`, no anonymous volume, state readable from the container                                                                                                            |
| `relay`          | `nodeInfo.relayUrl` is the production n0 relay set and no `iroh-canary` line appeared since the container started                                                                                                  |
| `connectionpath` | each peer's `connectionPath` and `syncState`; `WARN` on `unknown` (an idle peer) or a relay-only set, `FAIL` when a peer reports `syncState: error`, `SKIP` while no peer has joined                               |

`connectionPath` is advisory: it names the path a live connection selected, and falls back to the peer's open addresses, so a peer that is idle at probe time reports `unknown` (`specs/endpoint-runtime.md` § Connection Path Reporting, CONNPATH-003) — the normal state seconds after a restart. The gate therefore reports it and does not fail on it. The transport is judged by the peer's own `syncState` instead: `error` means the content this peer should have replicated could not be fetched, which is a broken transport whatever the path says. A relay-only peer set is a warning — a degraded path, not a broken one (§ Live direct-path gate).

The `images` gate is what makes the host record binding: the compose defaults are `:latest`, so only the `.env` digest (or the release record) can tell a correctly recreated stack from one that silently followed a moved tag. A host with neither record fails instead of falling back to the compose default.

The gate only reads (`docker inspect`/`cp`/`logs`/`exec` and the backend API — through the web container when the backend publishes no host port); it never restarts the stack. `--only <gate[,gate]>` measures a subset — a diagnostic aid, not a deploy path.

The gate runs before the release record is written, so a host records only releases that passed it (§ Releasing images).

## First boot (manual reference)

The Ansible flow above automates these steps; they are listed for understanding and for hosts where automation is not desired.

```bash
# on each host
git clone <this repo> && cd kinhive   # only for the compose file + docs
cp docker-compose.prod.yml /opt/kinhive/
cp scripts/deploy-gate.sh /opt/kinhive/
cp scripts/release-state.sh /opt/kinhive/
cd /opt/kinhive
echo "IROH_BIND_PORT=20123" > .env           # per-host values
echo "WEB_PORT=30123" >> .env
./release-state.sh pin --dir . \
    --backend-repo ghcr.io/kinhive/kinhive-backend \
    --web-repo ghcr.io/kinhive/kinhive-web   # pulls latest, records the digests in .env
docker compose -f docker-compose.prod.yml up -d
./deploy-gate.sh
```

`pin` pulls the published image tag, resolves it to a digest on the host and writes the two references into `.env`; that file is the record the gate checks and what a later `docker compose up -d` keeps running. The compose file itself only names the `latest` tags. For a temporary rollback, run `pin --tag sha-<older>` (or write the older digests into `.env` by hand) and recreate the stack (§ Images).

Then create a share in the web UI on host A, generate a ticket, and redeem it from host B's UI. Files sync directly between the two hosts over QUIC.

Manual setups reach the web UI on `WEB_PUBLISH_HOST` (`127.0.0.1` by default, i.e. an SSH tunnel, or the Story 72 login challenge via the `proxy` compose profile, whose Caddyfile the `proxy` Ansible role renders and validates). Put `WEB_PUBLISH_HOST=` (empty) in `.env` to serve the UI on every host interface of a setup that has no proxy in front.

The container's own bind address comes from `WEB_HOST` (`specs/web-infrastructure.md` § "Bind Address", WEBHOST-001): unset binds `127.0.0.1` inside the container, a set-but-empty value binds all interfaces. Compose passes `${WEB_HOST:-0.0.0.0}` so the published port has something to forward to; without a publish the app default keeps the UI on the container's loopback.

## Admin token

The control plane (`/api/*`) requires the node's admin token (`specs/operator-auth.md`). On first boot the backend generates it at `/data/iroh/admin.token` inside the `backend-data` volume (mode `0600`). Read it on the host and paste it into the web UI's token gate:

```bash
docker compose -f docker-compose.prod.yml exec backend cat /data/iroh/admin.token
```

To pin your own token instead of the generated one, set `BACKEND_ADMIN_TOKEN` in `.env` before the first boot. The Ansible flow does exactly that: it reads the pinned token from `<private-secrets>/backend_admin_token_<host>` (chmod 600, outside git) into the 0600 `.env`, and the `proxy` role injects the same value as `Authorization: Bearer …` toward the web backend — behind the Caddy challenge the owner never types it. The token is bearer-equivalent to full owner authority over the node: anyone holding it can create shares and issue tickets, so treat it like a password and put TLS in front of `WEB_PORT` (mikr.us subdomains terminate HTTPS; for a bare IP deployment use a reverse proxy or VPN).

## Owner-only web access (Story 72)

Both mikr.us hosts serve the web UI through Caddy (the `proxy` Ansible role): the public port answers with an HTTP basic-auth challenge and proxies authenticated traffic to the web UI on loopback, injecting the pinned admin token toward the backend. Only the configured hostname is served — direct IP/IPv6 access and any other `Host` header get the connection closed with no response.

### How the owner logs in

Open `https://<host-name>/` (the host's mikr.us subdomain). The browser challenges for user + password; enter the pair kept in the password manager. The password is never stored on any host — only its bcrypt hash is. The in-app admin-token gate stays behind the challenge as defense in depth. The UI probes `/api` before prompting for that token (`specs/web-infrastructure.md` § "Probe-First Auth Gate", WEBGATE-001): behind the challenge the app starts without a token prompt and sends no `Authorization` header of its own, and a stale stored token is dropped on the first `401` instead of reload-looping (WEBGATE-002).

### Secrets (operator host, never in git)

| File under `<private-secrets>/` | Content                                |
| ------------------------------- | -------------------------------------- |
| `web_basic_auth_user_<host>`    | login user (single line)               |
| `web_basic_auth_hash_<host>`    | bcrypt hash from `caddy hash-password` |
| `web_basic_auth_extra_<host>`   | extra logins (optional, below)         |
| `backend_admin_token_<host>`    | pinned admin token (§ Admin token)     |

`<host>` is the Ansible inventory hostname of the host. Generate the hash without ever storing the password:

```bash
docker run --rm -it caddy:2.11.7-alpine caddy hash-password
```

### Extra logins (test accounts)

`web_basic_auth_extra_<host>` (optional) lists additional basic-auth logins, one `<user> <bcrypt-hash>` line per user, same hash format as above. It exists for disposable test logins on test hosts, e.g. letting someone click through the UI during a demo. The proxy injects the same upstream admin token for **every** login, so an extra login acts with full owner authority — never treat it as a restricted account. Delete the line and re-run the playbook when the demo is over.

### Access logs

The proxy logs every request as JSON to the container's stdout (`docker logs <proxy>`): status, method, URI, client IP and `user_id` — the basic-auth login that was used. Credential-bearing headers (`Authorization`, `Cookie`, `Proxy-Authorization`, `Set-Cookie`) are stripped from the record, so passwords never reach a log. Requests without credentials show up with status `401` and no `user_id`.

### Rollout

Prerequisite: the web image must honor `WEB_HOST` so the UI binds inside the container (Story 72 web slice, WEBHOST-001); the `kinhive` role writes `WEB_HOST=0.0.0.0` and publishes the port on `127.0.0.1`, so only the local `proxy` reaches the UI. An image built before that slice ignores the knob and keeps the UI on the container's loopback, where the published port cannot reach it.

1. Create the three secret files per host (`chmod 600`) and keep the password in the password manager.
2. Set `proxy_public_hostname` (and any secret-path overrides) per host in the private inventory.
3. From `infra/`, run the playbook (above). The `proxy` role renders the 0600 Caddyfile, validates it with `caddy validate`, starts the `proxy` compose profile and verifies the challenge (`401`) and the foreign-`Host` abort.
4. From outside the host, verify the perimeter: `curl https://<host-name>/api/activity -o /dev/null -w '%{http_code}'` → `401`; `http://<host-ip>:<web-port>/` → no response.
5. Owner verification (Story 72 AC3/AC11): log in on both hosts and confirm the dashboard loads.

### Rotating access

- Password: run `caddy hash-password` again, replace `web_basic_auth_hash_<host>`, re-run the playbook (Caddy reloads in place).
- Login user: replace `web_basic_auth_user_<host>`, re-run the playbook.
- Extra logins: add or remove `<user> <bcrypt-hash>` lines in `web_basic_auth_extra_<host>`, re-run the playbook.
- Admin token: replace `backend_admin_token_<host>`, re-run the playbook (rewrites `.env` and the Caddy injection file, restarting the stack).

### Break-glass access

If Caddy or the password is unavailable, the web UI is reachable through an SSH tunnel to its loopback port (SSH is the authentication):

```bash
ssh -L 3000:127.0.0.1:3000 -p <ssh-port> root@<host-ip>
# then open http://127.0.0.1:3000/
```

The in-app admin-token gate still applies on that path — the pinned token lives in `<private-secrets>/backend_admin_token_<host>`.

## Operations

- **Upgrade:** `scripts/release.sh deploy` (§ Releasing images) resolves `latest` on each host, backs the data volume up, recreates the stack, runs the deploy gate and records the release. By hand: `docker compose -f docker-compose.prod.yml pull && docker compose -f docker-compose.prod.yml up -d` pulls and runs the `:latest` tags (add `--profile proxy` to also pull/refresh Caddy) — that path writes no backup and no record, so run `./release-state.sh pin` first when the host must keep a specific release, then `./deploy-gate.sh`.
- **Roll back an image:** `scripts/release.sh rollback` (§ Rolling back) redeploys the release the host recorded as previous, with the same backup and gate as a deploy. To pin a specific older release, deploy its tag (`scripts/release.sh deploy sha-<older>`); on a manual setup run `./release-state.sh pin --tag sha-<older>` (or write the older digests into `.env`) and recreate the stack — the host record is the only place an image reference is kept.
- **Rotate the admin token:** replace `<private-secrets>/backend_admin_token_<host>` and re-run the playbook (Ansible flow). On manual setups: delete `/data/iroh/admin.token` and restart the backend (or set `BACKEND_ADMIN_TOKEN` in `.env`). Every client that stored the old token returns to the token gate.
- **Revocation vs. the transport:** the default posture is open mode, where revoking a peer removes its grants but leaves its live connections up — the peer keeps what it already replicated and every new blob fetch is refused, while later file entries still replicate because the namespace key cannot be recalled. Run `IROH_PEER_WHITELIST=strict` on a deployment where revocation must also close the connection (`specs/authorization.md` § Periodic Authorization Enforcement, AUTH-022).
- **Backups:** back up the whole `<project>_backend-data` volume (`/data/iroh` inside it). It holds the SQLite stores, the synced blobs, and `secret.key`, the node's persistent identity. Losing `secret.key` means losing the node identity: issued tickets and entitlements that reference it stop matching and must be re-issued. `admin.token` lives there too — back it up with the volume, or be prepared to re-enter a fresh token in the UI.
- **HTTPS / domain:** mikr.us terminates HTTPS for its free subdomains and forwards to the pool port, which the `proxy` role serves behind a login challenge (Story 72); for your own domain put Cloudflare (or any reverse proxy) in front of `WEB_PORT`.
- **Logs:** `docker compose logs -f backend` (`RUST_LOG` controls verbosity). Caddy logs to stdout too: `docker compose logs -f proxy`.

## Troubleshooting

- Peers connect only via relay (slow): check that `IROH_BIND_PORT` matches the forwarded UDP port and that the host firewall allows UDP on it (`ss -ulpn | grep <port>` shows the listening socket). On a bridge deployment also confirm the published UDP mapping survived (`docker compose ps`) and that the network kept its IPv6 config (`docker network inspect <project>_kinhive-net`); a network recreated without it drops the direct IPv6 path (§ Network perimeter).
- `connection refused` reaching `BACKEND_STATS_PORT` from the host: expected — the API is not published on the host (§ Network perimeter). Use `docker compose exec backend …`, the deploy gate, or the web UI instead.
- `bind_addr`/startup failure mentioning the port: something else already holds the pinned UDP port — `IROH_BIND_PORT` must be unique per host.
- Identity changed after a restart: the `backend-data` volume was recreated or `secret.key` deleted. Restore the volume from backup. If `./deploy-gate.sh` reports an anonymous volume mounted at `/data/iroh`, the state is still in that volume — move it over (§ Data volume) before deleting anything.
- The backend exits with `cannot start: the owned Space … cannot be loaded`: usually the event store names snapshot blobs the blob store does not hold or cannot read, because only part of `/data/iroh` was restored or the disk is damaged; the end of the message names the blob. Restore the whole volume from one backup (§ Data volume). To give that Space up instead, move the key file named in the error (`/data/iroh/keys/<space id>.json`) out of the volume, start the backend and remove the Space; its source folder is not touched, but peers have to join a new Space.
- `docker compose up` reports `address already in use` (or the gate finds no container): the compose project name comes from the directory, so a second directory starts a second stack. Deploy from the directory the host was first deployed from, or set `kinhive_dir` in the private inventory (§ Data volume).
- Deploy gate reports `images FAIL`: the container does not match the reference the host recorded — a recreate followed a moved `:latest` tag, a local build replaced the image, or `.env` holds a tag instead of a digest or image ID. Run `scripts/release.sh deploy` (or `release-state.sh pin`) and recreate the stack; when the recorded reference is a `sha256:<id>`, re-run `scripts/hot-patch.sh` so the container runs the image that build produced.
- No login prompt (or an empty reply) on the public port: the `proxy` service is not running, or its Caddyfile host matcher does not match the `Host` header the mikr.us edge forwards. Check `docker compose logs proxy`; if the loopback probe passes but the outside check gets no response, set `proxy_public_hostname` to the hostname in the browser URL.
- Login accepted but the dashboard never loads: the injected admin token and the backend disagree (secret file and `.env` out of sync) — re-run the playbook.

## Fast iteration (hot-patch)

`scripts/hot-patch.sh` deploys a locally built backend and web to a running host. It is the repository's primary deploy path: it runs the same production stack the Ansible playbook does, because it replaces the images rather than the files inside a container, and the containers run on a read-only root filesystem (`specs/deployment-security.md` § "Container Surface", CONTAINER-003).

```
scripts/hot-patch.sh host-a             # one host
scripts/hot-patch.sh all                # every host in the private inventory
scripts/hot-patch.sh root@host:2222     # explicit target, no inventory needed
scripts/hot-patch.sh --local <dir>      # the deployment directory on this machine (no ssh)
```

The loop:

1. builds `kinhive-backend` for `x86_64-unknown-linux-musl` with `KINHIVE_BUILD_SHA` set to the checkout's commit, and the web bundle with `pnpm build:web`;
2. copies the artifacts to the host (`--local` skips this);
3. on the host, builds a thin image per service on top of the release the host records: the backend from `FROM <release digest>` plus the binary and migrations, the web from `FROM <release digest>` plus `src` and `public`;
4. writes the two image IDs into the deployment's `.env` and runs `docker compose up -d`;
5. waits for both compose healthchecks, probes `/api/nodeInfo` through the web port, and runs `deploy-gate.sh`.

No step writes into a running container — a read-only rootfs refuses that write, and the gate's `binary` check now compares the running binary with an image that contains it. The base is always the recorded release digest (`deploy-state.json`, or a digest in `.env`), never `:latest` and never the previous hot-patch image; a host that records no digest refuses the loop unless it opted in to a pinned tag base (`KINHIVE_ALLOW_TAG_BASE`, below). The loop is about two minutes with a warm cargo cache.

`.env` holds `sha256:<image id>` after a hot-patch, because a locally built image carries no `RepoDigests`. `deploy-state.json` is left alone: it still describes the last released deploy, which is what `scripts/release.sh status` reports and what a rollback returns to. A full deploy re-resolves a released tag and overwrites `.env` with its digests (§ Releasing images), which returns the host to a released image.

The binary is static, so it runs on any image base regardless of the base's glibc — the loop does not break when the runtime base moves (e.g. `cc-debian12` to `cc-debian13`). One-time toolchain setup on the build machine:

```
rustup target add x86_64-unknown-linux-musl
# musl-gcc wrapper pointing at a user-local musl (see no-root musl installs);
# override the path with MUSL_CC if it is not ~/.local/bin/musl-gcc
```

`HOTPATCH_TARGET=gnu` switches to a libc-linked build (only works when the container glibc is new enough).

### A stack that is not the production pair

A target that does not run the read-only pair — for example a writable-rootfs stack with its own compose file and images pinned by tag — hot-patches through three host-side knobs, which `scripts/hot-patch.sh` forwards to the remote run and to `--local` when set:

- `KINHIVE_COMPOSE_FILE` — the compose file the stack runs (default `docker-compose.prod.yml`, relative to the deployment directory; absolute paths work too).
- `KINHIVE_DOCKER` — the docker invocation prefix, split on whitespace (default `docker`). A packaged docker may accept only its absolute binary path under `sudo -n`, so the value is a whole argv prefix such as `sudo -n /usr/local/bin/docker`.
- `KINHIVE_ALLOW_TAG_BASE=1` — accepts a tag pinned in `.env` as the build base when the image is present on the host and the tag is not `:latest`. The digest rule stays the default: it is what keeps a moved tag from silently changing what runs, so the tag path is an explicit opt-in rather than a fallback. `deploy-state.json` is untouched either way — the hot-patch stays the last writer of `.env`.

Host data is read from the private inventory (`<private-inventory>`, override with `MIKRUS_INVENTORY`); nothing in this repository names a host. The disclosure policy behind that rule (owner decision): the repository, its issues and its PRs may say that deployments run on mikr.us VPS hosts and on a Synology NAS owner node, and may state a rationale tied to a product condition — "a packaged docker accepts only its absolute binary path under `sudo -n`" is the reason `KINHIVE_DOCKER` takes a whole argv prefix. They never carry host names, public IPs, domain names, OS build identifiers or package versions tied to one machine; LAN IPs are permitted but not needed.
