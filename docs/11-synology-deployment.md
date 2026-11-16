# Synology NAS deployment

How to run Kinhive on a Synology NAS, sharing a directory that is mounted **read-only** so a
bug in the product can never modify the data it publishes.

> **Status: measured on DSM 7.x.** The shape in this guide is the one that
> runs on real hardware: host networking, AppArmor opted out, an absolute docker path, a data
> volume found rather than assumed. Every step below was executed on such a box unless it is
> marked **(unverified)**.
>
> The read-only-source half is covered by automated tests in this repository
> (`packages/backend/tests/read_only_source.rs`) and by the guarantee in
> `specs/watcher-behavior.md` § "Read-Only Source Roots"; it is also confirmed live by the checks
> in § 10.
>
> **Not verified:** driving the stack from the `Container Manager` project UI (§ 7, Route A). The
> package on the measured box ships a stale UI and docker is driven from the CLI there, so Route A
> is documented from DSM's behaviour rather than from a run. Route B is the verified path.

## What this deployment is

One Kinhive node on the NAS, publishing one or more shared folders. The folders are mounted
into the backend container read-only, which puts the Space in **publishing-only mode**: the
watcher publishes local content to peers and the node never writes remote content back. See
`specs/watcher-behavior.md` § "Read-Only Source Roots" for the guarantee and its test.

A writable mount keeps the normal bidirectional behaviour (remote peers' changes are applied
into that directory). Choose the read-only mount unless you explicitly want that.

This guide assumes a single NAS behind a home router; a second peer (a laptop, or the VPS
deployment from `docs/10-deployment.md`) is enough to validate the sync path.

## Contents

- [Prerequisites](#prerequisites)
- [1. Find the data volume](#1-find-the-data-volume)
- [2. Prepare the published folder](#2-prepare-the-published-folder)
- [3. Create the state folder](#3-create-the-state-folder)
- [4. Compose file](#4-compose-file)
- [5. Environment](#5-environment)
- [6. Registry login](#6-registry-login)
- [7. Start the stack](#7-start-the-stack)
- [8. HTTPS and authentication](#8-https-and-authentication)
- [9. Publish a read-only share](#9-publish-a-read-only-share)
- [10. Verification checklist](#10-verification-checklist)
- [11. Operations](#11-operations)
- [12. Known limits and follow-ups](#12-known-limits-and-follow-ups)

## Prerequisites

- DSM 7.x with the `Container Manager` package (DSM 7.1 and older ship `Docker`; the UI differs —
  not covered here). Measured on DSM 7.x.
- An account that can manage containers. On DSM that means either an administrator account, or a
  non-admin account with a sudoers rule limited to the docker binary — see § 7, Route B, for the
  invocation difference that rule creates.
- A **data volume** with room for the published tree. Do not assume `/volume1`; § 1 shows how to
  find the real one.
- A shared folder holding the data to publish, and a second shared folder for the stack's state
  and compose files.
- A **separate** shared folder for the backend's own state (the event store, blob store, doc
  store and node identity). Do not put it inside the published share.
- A GitHub credential that can read both container packages (a classic personal access token with
  `read:packages`). The images are private, so an anonymous pull is refused — § 6.

## 1. Find the data volume

DSM numbers volumes by creation order, and the number is **not** a constant. On the measured box
`/volume1` exists but is an empty directory on the root filesystem, while the only data
volume is a different one (btrfs). Following a guide that hard-codes `/volume1` puts the
compose file, the node's state and the published tree on the root partition, which fills it and
takes DSM's own services down with it.

Find the real volume before creating anything:

```bash
df -h /volume*
```

The line whose mount point is `/volumeN` with the large size is the data volume. Two more
confirmations:

```bash
ls -d /volume*                     # which volume directories exist
sudo -n /usr/local/bin/docker info --format '{{.DockerRootDir}}'
```

`DockerRootDir` names the volume the daemon itself stores images on — a good sign that the volume
is a real one and has space. In DSM's UI the same fact is visible under `Control Panel` →
`Shared Folder`, which shows each folder's volume.

Throughout this guide `<volume>` stands for that path. Substitute your own everywhere it appears.

## 2. Prepare the published folder

1. `Control Panel` → `Shared Folder` → create or pick the folder to publish, e.g. `nas-share`.
   **(unverified)** — the folder on the measured box already existed, so the creation dialog was
   not exercised.
2. Give the account that runs the container **read-only** access to it if you also want the
   shared-folder ACL to enforce this. **(unverified)**

Neither of those is the guarantee. **DSM's shared-folder ACL does not constrain a container**: a
bind mount reaches any host path the daemon can reach, and the backend container runs as its own
non-zero uid (§ 4) — an identity DSM's ACL does not know. The `:ro` flag on the bind mount is the
only thing that stops the workload writing into a published folder, which is why § 4 and § 10 both
check it.

Keep the folder writable from your own workstation through SMB if you want to drop files into
it; the container's view is read-only even when yours is not.

## 3. Create the state folder

```
<volume>/docker/kinhive/
├── docker-compose.yml
├── .env
└── data/            # the backend's own state, one bind mount
```

The `data/` directory becomes the container's `/data/iroh`: it holds `secret.key` (the node
identity), `admin.token`, `tickets.sqlite3` and the blob/doc stores. Back it up as one unit —
grants and entitlements are bound to the identity in `secret.key`.

On DSM the volume root and `/volumeN/docker` are owned by `root` with mode `dr-xr-xr-x`, so a
non-admin account cannot create the stack directory itself. Create it once as an admin and hand it
to the account that will run the stack:

```bash
sudo mkdir -p <volume>/docker/kinhive
sudo chown <service-account>:users <volume>/docker/kinhive
```

## 4. Compose file

The production compose file (`docker-compose.prod.yml`) is written for a VPS: it runs `backend`
and `web` on a dedicated bridge network with IPv6 subnets enabled
(`specs/deployment-security.md` § "Network Perimeter"). **That file cannot start on this
hardware.** Copy the block below into `<volume>/docker/kinhive/docker-compose.yml` instead.

```yaml
# Kinhive single-node stack on a Synology NAS.
# Deviations from docker-compose.prod.yml, each forced by the DSM kernel:
#   - host networking: the kernel has no iptables `raw` table, so Docker's
#     direct-access filtering cannot install its rule and no bridge container
#     can start;
#   - AppArmor opted out per container: apparmor_parser segfaults, so the
#     docker-default profile never loads;
#   - IPv4 only: the daemon has IPv6 disabled.
services:
  backend:
    image: ${KINHIVE_BACKEND_IMAGE:-ghcr.io/kinhive/kinhive-backend:latest}
    restart: unless-stopped
    # The image's non-zero uid; override with KINHIVE_BACKEND_UID in .env to run
    # as the account that owns ./data (docs/10-deployment.md § Data volume).
    user: ${KINHIVE_BACKEND_UID:-65532}
    network_mode: host
    security_opt:
      - apparmor=unconfined
      - no-new-privileges=true
    cap_drop:
      - ALL
    pids_limit: 256
    environment:
      IROH_DATA_DIR: /data/iroh
      IROH_BIND_PORT: ${IROH_BIND_PORT:-20123}
      BACKEND_STATS_PORT: ${BACKEND_STATS_PORT:-46815}
      BACKEND_ADMIN_TOKEN: ${BACKEND_ADMIN_TOKEN:-}
      RUST_LOG: ${RUST_LOG:-info}
    volumes:
      - ./data:/data/iroh
      - <volume>/nas-share:/shares/nas-share:ro
    healthcheck:
      test: ["CMD", "/usr/local/bin/health-probe"]
      interval: 30s
      timeout: 3s
      retries: 3
      start_period: 10s

  web:
    image: ${KINHIVE_WEB_IMAGE:-ghcr.io/kinhive/kinhive-web:latest}
    # The distroless entrypoint is /nodejs/bin/node, so the command is the script
    # path alone (docker-compose.prod.yml sets the same).
    command: ["src/server.mts"]
    restart: unless-stopped
    user: ${KINHIVE_WEB_UID:-65532}
    network_mode: host
    security_opt:
      - apparmor=unconfined
      - no-new-privileges=true
    cap_drop:
      - ALL
    pids_limit: 256
    environment:
      WEB_HOST: ${WEB_HOST:-0.0.0.0}
      WEB_PORT: ${WEB_PORT:-3000}
      BACKEND_STATS_HOST: 127.0.0.1
      BACKEND_STATS_PORT: ${BACKEND_STATS_PORT:-46815}
    depends_on:
      backend:
        condition: service_healthy
    healthcheck:
      test:
        [
          "CMD",
          "/nodejs/bin/node",
          "-e",
          "fetch('http://127.0.0.1:${WEB_PORT:-3000}/api/nodeInfo').then(r=>process.exit(r.status===401?0:1)).catch(()=>process.exit(1))",
        ]
      interval: 30s
      timeout: 3s
      retries: 3
      start_period: 10s
```

Replace `<volume>` with the path from § 1. `:ro` is the whole guarantee at the mount level. Mount
the same path **without** `:ro` only if you want the node to write remote peers' content into it.

The `./data` bind mount replaces the `backend-data` named volume, so the state sits in the folder
you back up with DSM.

### Why host networking is required

The DSM kernel has no iptables `raw` table. Docker's direct-access filtering
installs a rule there, so **every** bridge container fails to start — not just this stack, and not
just user-created bridges. What you see:

```
$ docker run --rm --security-opt apparmor=unconfined alpine true
docker: Error response from daemon: failed to set up container networking:
  failed to create endpoint <name> on network bridge:
  Unable to enable DIRECT ACCESS FILTERING - DROP rule:
  (iptables failed: iptables --wait -t raw -A PREROUTING -d 172.17.0.2 ! -i docker0 -j DROP:
   iptables v1.8.3 (legacy): can't initialize iptables table `raw': Table does not exist
   (do you need to insmod?))
```

The daemon also has IPv6 disabled, so `docker network create --ipv6` fails on the missing
`ip6tables` `nat` table. A compose file that declares IPv6 subnets therefore cannot be rescued by
editing the network — the IPv4-only host-network shape is the one that runs.

Under host networking:

- both services share the host's network namespace, so `ports:` has no effect: compose warns
  `Published ports are discarded when using host network mode` and the containers bind the ports
  directly. Leave the mappings out rather than relying on the warning — the port a reader thinks
  they published is not the one the container listens on;
- the web container's `WEB_PORT` is reachable on every interface the host has, which is what
  `WEB_HOST=0.0.0.0` in § 5 is for;
- the backend's API stays on loopback because `BACKEND_STATS_HOST` is left unset, defaulting to
  `127.0.0.1,::1` (`specs/operator-auth.md` § "Network Binding"). **Do not set it to `::` here** —
  that is the bridge-network value, and on the host network it would publish the token-gated API
  on the LAN.

### Why AppArmor is opted out

`apparmor_parser` segfaults on this kernel, so the `docker-default` profile never loads and Docker
refuses to start any container:

```
$ docker run --rm --network host alpine true
docker: Error response from daemon: AppArmor enabled on system but the docker-default profile
could not be loaded: running '/sbin/apparmor_parser -Kr' failed with output:
Warning from stdin (line 1): apparmor_parser: cannot use or update cache, disable, or
force-complain via stdin
error: signal: segmentation fault (core dumped)
```

`security_opt: [apparmor=unconfined]` on both services is what makes them start. It is a
per-container opt-out, not a daemon change: nothing else on the box is affected.

### What the image runs as

Both images run as a non-zero uid: **65532** (`nonroot` in both distroless bases — the backend's
`cc-debian13` and the web server's `nodejs26-debian13`). Neither is your DSM account, and a
container carries no host groups — only that number — so two host paths need permissions for it:

- `<volume>/docker/kinhive/data` must be writable by 65532. It holds `secret.key`, `admin.token`
  and the stores, so a permission error at startup is this, not a volume that filled up. Hand it
  over once, before the first start:

  ```bash
  sudo chown -R 65532 <volume>/docker/kinhive/data
  ```

- the published folder (`:ro`) must be **readable** by 65532 for the initial scan. A folder you
  can read through one of your groups is not automatically readable by the container. Probe it
  with the uid the stack runs as:

  ```bash
  sudo -n /usr/local/bin/docker run --rm --network none -u 65532 \
    -v <volume>/nas-share:/s:ro alpine:3 ls /s >/dev/null && echo readable
  ```

If a folder cannot be loosened, run the stack as the account that owns it instead: set
`KINHIVE_BACKEND_UID=<uid of that account>` in `.env` (`id -u <account>`) and recreate the stack.
`data/` then needs no chown, because the container and the account are the same uid.

Whatever uid it runs as, the `:ro` mount is the only thing keeping the container out of the
published folder — DSM's shared-folder ACL is not a boundary for a container.

## 5. Environment

`.env` next to the compose file:

```dotenv
IROH_BIND_PORT=20123
WEB_PORT=3000
WEB_HOST=0.0.0.0
BACKEND_ADMIN_TOKEN=<long random token>
RUST_LOG=info
# Optional: run the backend as the uid that owns ./data (an account on this box)
# instead of the image's 65532; see § 4.
# KINHIVE_BACKEND_UID=1026
```

- `IROH_BIND_PORT` is **UDP**. Peers reach this node on it; it must be forwarded on the router.
- `WEB_PORT` is TCP.
- `BACKEND_ADMIN_TOKEN` pins the API token. Leave it empty to have the backend generate
  `data/admin.token` on first boot.
- `WEB_HOST` depends on the shape, and the two values are not interchangeable:
  - **host networking (the shape this hardware requires): `0.0.0.0`.** The container shares the
    host's network namespace, so a loopback bind is reachable only from the NAS itself and a TLS
    edge on another host cannot reach the web port at all.
  - **bridge networking (a host where bridges work): `127.0.0.1`.** There the compose `ports:`
    mapping is the exposure boundary and the container should bind loopback behind it.

  The web server's own default when the variable is unset is `127.0.0.1`, so leaving it out is
  the bridge answer, not a neutral one.

## 6. Registry login

Both images live in the GitHub Container Registry and are **private**. An anonymous request for a
pull token answers `401`, so `compose pull` refuses before anything else happens — this is the
first thing a fresh reader hits.

1. Create a **classic** personal access token with the `read:packages` scope. Nothing else is
   needed for pulling.
2. Log in once on the NAS:

```bash
printf '%s' "$GHCR_READ_TOKEN" | sudo -n /usr/local/bin/docker login ghcr.io -u <github-user> --password-stdin
```

A public repository does **not** make its packages public; package visibility is a separate
setting. If a pull answers `denied` or `unauthorized`, the missing piece is this login or the
access grant, not the image name.

## 7. Start the stack

### Route A — `Container Manager` project (**unverified**)

1. `Container Manager` → `Project` → `Create`, name `kinhive`, path `<volume>/docker/kinhive`,
   source "Use existing docker-compose.yml". **(unverified)**
2. Enable "Start the project automatically when the system boots" — this is the stack's restart
   policy in DSM's own bookkeeping. **(unverified)**
3. Container Manager refuses read-only bind mounts in some versions; if the project fails to start
   with a mount error, use Route B and check the log. **(unverified)**

**This route was not exercised on the measured box.** The `Container Manager` package there ships
a stale UI and the stack is driven from the CLI, so treat Route A as a convenience you may have to
abandon in favour of Route B rather than the happy path. The compose file in § 4 is what both
routes consume, so a Route A failure is a UI problem, not a stack problem.

### Route B — CLI (measured)

```bash
ssh <user>@<nas>
cd <volume>/docker/kinhive
sudo -n /usr/local/bin/docker compose up -d --wait --wait-timeout 240
```

Two details decide whether this works:

- **Use the absolute binary path.** On DSM, `/usr/local/bin/docker` is a symlink into the
  `Container Manager` package and bare `docker` is **not on `PATH`** for a non-admin login
  (`PATH=/usr/bin:/bin:/usr/sbin:/sbin`). A sudoers rule that grants docker access names the
  absolute path, so `sudo docker compose …` matches nothing and fails with:

  ```
  sudo: a password is required
  ```

  That message reads like a missing privilege, but the account does have the grant — it is the
  command form that is wrong. Read the granted paths once with `sudo -n -l` and use them verbatim.

- **`docker compose` (v2+), not `docker-compose`.** Measured: `Docker Compose version v5.3.1`.
  Check with `/usr/local/bin/docker compose version` before scripting anything.

`--wait` returns only once every healthcheck passes, so a successful exit means both services are
healthy rather than merely started.

## 8. HTTPS and authentication

The web UI needs an authenticated HTTPS entry; the backend's API stays on loopback and keeps
requiring the admin token. The app performs no user authentication of its own — that is delegated
to whatever sits in front of `WEB_PORT` (`docs/10-deployment.md` § "Delegated Auth").

Three postures work. Pick one; the first is the one measured on this hardware.

### Posture 1 — external TLS edge with a LAN IP allowlist (measured)

A reverse proxy on a **different host** terminates TLS for a hostname that resolves to the NAS,
and an IP-allowlist middleware admits only LAN addresses. The NAS itself runs no TLS edge. This is
the posture the measured deployment uses, and it is a good fit for a NAS: the box has no usable
certificate of its own, and the allowlist means the UI is never reachable from outside the LAN
even though the port is bound on all interfaces.

Requirements:

- `WEB_HOST=0.0.0.0` (§ 5) so the proxy host can reach the web port;
- the proxy's upstream is the NAS's LAN address and `WEB_PORT`;
- the allowlist covers the LAN ranges the owner actually browses from.

The middleware is not part of Kinhive. Any proxy that terminates TLS and can restrict by source
address does the job — traefik's `ipAllowList`, nginx's `allow`/`deny`, or the platform's own
firewall.

**This posture is why an external probe answers `403`, not `401`** — see § 10.

### Posture 2 — the shipped Caddy profile

Run the stack with `--profile proxy` and publish `WEB_PORT`. Caddy answers with an HTTP basic-auth
challenge and injects the admin token upstream. Requires `Caddyfile` and `secrets/admin_token`
next to the compose file, as `docs/10-deployment.md` § "Owner-only web access" describes. This is
the VPS posture; on the NAS it needs a certificate story of its own, which the box does not
provide. **(unverified on DSM)**

### Posture 3 — DSM's own reverse proxy

`Control Panel` → `Login Portal` → `Advanced` → `Reverse Proxy` → source `HTTPS` on a local port,
destination `HTTP` `127.0.0.1:3000`, plus a certificate from `Control Panel` → `Security` →
`Certificate`. Let's Encrypt needs the NAS reachable from the internet on port 80/443 for the
challenge — in a home NAT that is a port-forward decision you have to make. DSM's reverse proxy
adds no authentication of its own, so pair it with Posture 2 or another forward-auth.
**(unverified)**

### Do not expose the backend's API

The API port has no transport security and its only control is the admin token. Under host
networking it stays on loopback because `BACKEND_STATS_HOST` is unset (§ 4); leave it that way.

## 9. Publish a read-only share

1. Open the web UI over HTTPS and create a Space with the root path **inside the container**, e.g.
   `/shares/nas-share`. The UI validates the path; a read-only mount is accepted.
2. The Space reports **publishing-only**: `GET /api/shareSyncProgress?shareId=<id>` returns
   `phase: completed`, `isError: false` and the message `Read-only source root: publishing local
changes only; remote changes are not applied`. No read-mirror loop runs for it.
3. Create an invite (Read) and redeem it on a second peer. Its content must arrive there; nothing
   is written back into the published folder.

## 10. Verification checklist

Run these on the NAS after the first boot. The expected values are what the running stack
answered on the measured box; the one row that needs a second peer is marked.

```bash
D="sudo -n /usr/local/bin/docker"
cd <volume>/docker/kinhive
```

| Check                     | Command                                                                                              | Expected                                                                   |
| ------------------------- | ---------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------- |
| Stack is up               | `$D compose ps`                                                                                      | `backend` and `web` running, both healthy                                  |
| Web gate is on            | `curl -s -o /dev/null -w '%{http_code}' http://127.0.0.1:3000/api/nodeInfo`                          | `401` — the web proxy reaches the backend and the admin token is enforced  |
| Backend API is not public | from another LAN machine, request the backend port                                                   | connection refused: no listener is reachable off-host                      |
| Read-only mount is real   | `$D inspect -f '{{range .Mounts}}{{.Source}} rw={{.RW}}{{"\n"}}{{end}}' $($D compose ps -q backend)` | every published folder listed with `rw=false`; `./data` with `rw=true`     |
| Container user            | `$D inspect -f '{{.Config.User}}' $($D compose ps -q backend)`                                       | `65532` (the image's `nonroot` uid) or your `KINHIVE_BACKEND_UID`; see § 4 |
| Node identity persists    | restart the stack, then compare `data/secret.key` before and after                                   | identical file; peers keep their grants                                    |
| Publish works             | add a file to the shared folder from your workstation, watch the peer                                | the file appears on the peer                                               |
| Source metadata unchanged | snapshot `stat -c '%n\|%s\|%Y\|%a\|%i'` over the source root, restart, repeat, `diff`                | no difference                                                              |

The "Publish works" row needs a joined second peer and was not re-run against the real Space on the
measured box; its half of the contract is covered by the tooling test below, which joins a real
peer and asserts the content arrives. Every other row was executed there.

**"Nothing is written back" is not a `find` over the source tree.** The guarantee is the `:ro`
mount, and the check for it is the "Read-only mount is real" row: `rw=false` on every published
folder. A `find -newer` sweep proves only that nothing happened to have been written during the
window you looked at, and it breaks the moment the path is wrong — which is exactly what a
hard-coded `/volume1` produces. The metadata row is the second half: `size`, `mtime`, `mode` and
`inode` identical across a restart means the initial scan and the publish did not touch the
source.

The automated proof of the "no write" guarantee is in this repository, not on the NAS:
`packages/backend/tests/read_only_source.rs` runs the whole lifecycle (scan, watcher, create,
join, conflict resolution, restart, share removal) under a syscall probe and fails on any
mutating call under the source root.

### Reading a `403` versus a `401`

The two answers mean different things and both are correct:

| Probe                                          | Answer | What refused it                             |
| ---------------------------------------------- | ------ | ------------------------------------------- |
| off-LAN, through the perimeter hostname        | `403`  | the TLS edge's IP allowlist, before the app |
| on-LAN, unauthenticated, to the web port       | `401`  | the app's admin-token gate                  |
| loopback, unauthenticated, to the backend port | `401`  | the app's admin-token gate                  |

A `403` carries no `www-authenticate` header; a `401` carries
`www-authenticate: Bearer realm="kinhive"`. If an off-LAN probe answers `401` instead of `403`,
the allowlist is not in front of that route — fix that before reading the answer as a pass.

## 11. Operations

- **Logs**: `$D compose logs -f backend`; the publishing-only decision is logged as
  `share root is read-only; publishing only` at `info`. The backend image is distroless, so
  `docker exec … sh` does not work — inspect files through a helper container that mounts the data
  directory, and run it with `--network none`.
- **Restart policy**: `restart: unless-stopped` in the compose file. On Route B it survives a NAS
  reboot with no intervention; verify `secret.key` and `admin.token` are byte-identical afterwards.
  **(unverified for route A)**
- **Updates**: `$D compose pull && $D compose up -d --wait`. Pin the images explicitly in `.env`
  (`KINHIVE_BACKEND_IMAGE` / `KINHIVE_WEB_IMAGE`, by tag or `@sha256:` digest) so a later `pull`
  cannot silently revert the stack to an older build. A read-only source never needs a re-index
  after an update; the watcher restores it at startup.
- **Backup**: `data/` (identity, tickets, event store) and the published folder are separate
  concerns; back up `data/` with the NAS's own snapshot tooling. `secret.key` is the node identity
  — losing it orphans every Space the node joined.

## 12. Known limits and follow-ups

- **SMB concurrency**: if the same folder is also shared over SMB and a Windows/macOS client
  writes into it, the watcher sees those writes as ordinary local changes and publishes them.
  Case-insensitive and Unicode collisions between such clients are the cross-OS work of Story
  71 (#186); two clients creating `Report.txt` and `report.txt` from different machines is not
  yet covered by a test.
- **DSM variance**: ext4 and btrfs volumes behave differently for the name probe
  (`FsCapabilities::probe`), and `Container Manager` differs across DSM versions. Record the
  DSM version and volume type in the run when you validate it.
- **Home NAT / CGNAT**: without a forwarded UDP port the node falls back to relaying, which
  still syncs but through a relay, and a relay throttles large transfers. A tunnel
  (Tailscale/WireGuard) is the alternative when inbound ports are impossible; it is not covered by
  this guide.
- **Container Manager project UI**: Route A is unverified (§ 7). A run on a box whose package UI
  is current should either confirm it or replace it with the CLI as the primary route.
