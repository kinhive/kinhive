# Joiner quickstart

Take a machine from "nothing installed" to a Space synced locally, then measure the sync and report what you saw. This guide is for the person the owner invited — the **joiner**. It needs Docker and nothing else: no repository checkout, no Rust, no Node.

> Polish version / Wersja polska: [12-joiner-quickstart.pl.md](12-joiner-quickstart.pl.md)

The owner side is out of scope. Owner deployments are covered by `10-deployment.md` (VPS) and `11-synology-deployment.md` (NAS); this document covers only the joiner's machine.

## Contents

- [What you need](#what-you-need)
- [Getting the images](#getting-the-images)
- [A compose file for a joiner](#a-compose-file-for-a-joiner)
- [First boot and the admin token](#first-boot-and-the-admin-token)
- [Join a Space](#join-a-space)
- [Selective sync](#selective-sync)
- [Verify the sync](#verify-the-sync)
- [Measure the sync](#measure-the-sync)
- [Report back](#report-back)
- [Troubleshooting](#troubleshooting)

## What you need

- Docker Engine with the Compose plugin (`docker compose version`), on Linux, macOS or Windows. This guide is written for a machine you own and use directly — a laptop or a desktop.
- Free disk for **two** copies of the synced content: the mirrored files, plus the backend's own blob store, which keeps the content it fetched. Budget roughly twice the Space's size — or twice the **selected subset** if you filter what you download (see [Selective sync](#selective-sync)). The two container images take about 0.7 GB together.
- The invite string from the owner. It starts with `kinhive1_` and is a single long line.
- Access to the container images — see the next section. A GitHub account and a repository checkout are **not** the same thing as access to the images.

The commands below were run end to end on Linux with Docker Engine. The compose file itself uses nothing platform-specific — a plain bridge network, no fixed subnets — so it is expected to work under Docker Desktop on macOS and Windows too, but that has not been measured. Where a command is GNU-specific (`sha256sum`, `du -sb`) the macOS equivalent is given beside it.

Start with a **small** Space. A first walkthrough against a large published tree tells you nothing you cannot learn from a folder of a few files, and it makes every mistake expensive. Ask the owner for a small Space for the first pass, confirm the whole flow works, and only then point the same node at something bigger.

## Getting the images

Kinhive ships as two container images:

- `ghcr.io/kinhive/kinhive-backend:latest` — the node: Iroh endpoint, the HTTP API, the stores.
- `ghcr.io/kinhive/kinhive-web:latest` — the web UI and the `/api` proxy in front of the node.

**Access prerequisite.** The images live in the GitHub Container Registry. Unless the owner has told you the packages are public, they are private, and pulling them needs a GitHub account that has been granted read access to both packages, plus a registry login:

1. Ask the owner to grant your GitHub account read access to the `kinhive-backend` and `kinhive-web` packages.
2. Create a **classic** personal access token with the `read:packages` scope. Nothing else is needed for pulling.
3. Log in once on the machine that will run the stack:

```bash
docker login ghcr.io -u <your-github-username>
# paste the token when prompted for a password
```

A public repository does **not** make its packages public. Package visibility is a separate setting the owner flips per package, and it is one-way — so "the repo is public" is not a reason to expect an anonymous pull to work. If a pull answers `denied` or `unauthorized`, the missing piece is the access grant or the login above, not the image name.

Pull both images explicitly so a failure surfaces before anything else runs:

```bash
docker pull ghcr.io/kinhive/kinhive-backend:latest
docker pull ghcr.io/kinhive/kinhive-web:latest
```

## A compose file for a joiner

The production compose file in the repository is written for a VPS behind a perimeter proxy: it pins IPv6 subnets on its own bridge network and expects Caddy in front of the web port. Docker Desktop on macOS and Windows may refuse that network outright, and none of the perimeter pieces are needed on a machine only you use.

Create one directory for the stack and put this file in it as `docker-compose.yml`. It is self-contained: a plain bridge network, no fixed subnets, no IPv6 pinning, no proxy.

```yaml
services:
  backend:
    image: ghcr.io/kinhive/kinhive-backend:latest
    restart: unless-stopped
    # The image's non-zero uid (65532). Either give ./data and ./sync to that uid,
    # or run as yourself by setting KINHIVE_BACKEND_UID=$(id -u) in .env.
    user: ${KINHIVE_BACKEND_UID:-65532}
    security_opt:
      - no-new-privileges=true
    cap_drop:
      - ALL
    pids_limit: 256
    ports:
      # UDP, published 1:1. This is the sync plane: peers reach this node on it.
      - "20123:20123/udp"
    environment:
      IROH_DATA_DIR: /data/iroh
      IROH_BIND_PORT: "20123"
      BACKEND_STATS_PORT: "46815"
      # `::` is dual-stack inside the container network, so the web container
      # reaches the API by service name. The port is never published.
      BACKEND_STATS_HOST: "::"
      RUST_LOG: info
    volumes:
      # The node's own state: identity, event store, blob store. Back this up.
      - ./data:/data/iroh
      # Where joined Spaces land. Must be writable.
      - ./sync:/sync
    healthcheck:
      test: ["CMD", "/usr/local/bin/health-probe"]
      interval: 30s
      timeout: 3s
      retries: 3
      start_period: 10s

  web:
    image: ghcr.io/kinhive/kinhive-web:latest
    restart: unless-stopped
    security_opt:
      - no-new-privileges=true
    cap_drop:
      - ALL
    pids_limit: 256
    ports:
      # Loopback only: the UI is for this machine.
      - "127.0.0.1:3000:3000/tcp"
    environment:
      WEB_HOST: 0.0.0.0
      WEB_PORT: "3000"
      BACKEND_STATS_HOST: backend
      BACKEND_STATS_PORT: "46815"
    depends_on:
      backend:
        condition: service_healthy
    healthcheck:
      # No base-specific node path: PID 1 is the web server's own node.
      test:
        [
          "CMD",
          "${KINHIVE_WEB_PROBE:-/proc/1/exe}",
          "-e",
          "fetch('http://127.0.0.1:3000/api/nodeInfo').then(r=>process.exit(r.status===401?0:1)).catch(()=>process.exit(1))",
        ]
      interval: 30s
      timeout: 3s
      retries: 3
      start_period: 10s
```

Create the two directories before the first start, and decide which uid may write them:

```bash
mkdir -p data sync
# Either run the backend as yourself, so both directories are yours already:
echo "KINHIVE_BACKEND_UID=$(id -u)" >> .env
# …or keep the image's uid 65532 and hand it the directories (Linux hosts):
sudo chown -R 65532 data sync
```

They have to exist first. Docker creates a missing bind-mount source itself, but it creates it as `root`, and then neither you nor the container can write into it — which is what the join needs. The backend image runs as uid 65532 unless `KINHIVE_BACKEND_UID` says otherwise, and that uid is the only identity the container has: it does not inherit your account's groups.

| Path     | What it holds                                                     |
| -------- | ----------------------------------------------------------------- |
| `./data` | The node's identity, event store, blob store and the admin token. |
| `./sync` | Joined Spaces, one subdirectory per Space.                        |

`./data` is the node. Its `secret.key` is the identity peers know this node by, and its `admin.token` is the credential the UI asks for. Copy the directory as one unit if you back it up; a restored `secret.key` keeps the same node identity, and tickets and grants are bound to it.

`./sync` must be writable by the uid the container runs as. A joined Space is a **copy** — you are not editing the owner's files, and nothing you do here changes what the owner sees. Synced files are written with mode `0644` under that uid: with the image's 65532 they are not yours, so you can read and checksum them without `sudo` but not edit them in place; run the container as yourself and they are yours, and editing one changes only your mirror — never the owner's copy.

### Reaching the UI from another machine

The compose file above publishes the web port on `127.0.0.1`, which is the right default for the reader this guide is written for: you, on the machine running the stack, opening `http://127.0.0.1:3000`. Nothing outside that machine can reach the UI.

If you need to open the UI from a different machine on your network, change that one line to publish on all interfaces:

```yaml
ports:
  - "3000:3000/tcp"
```

Understand what that exposes before you do it: the UI is then reachable by anything that can route to your machine, and the only thing in front of it is the admin token. Do not do this on a network you do not control, and do not put the port on the public internet — a joiner node is a client, and it has no perimeter proxy in this setup. An SSH tunnel to the loopback port is the safer way to reach a remote machine's UI.

### The UDP port

`20123/udp` is the sync plane. It is published 1:1 because peers connect to this node on it, and a pinned port is what lets them do that without hole punching. Change the number if it collides with something on your machine — change it in **both** places, the `ports` entry and `IROH_BIND_PORT`, or the node will listen on one port and nothing will reach it on the other.

On a machine behind a router this port does not need a forward to **join** a Space: the joiner dials out to the owner, and the connection is established in that direction. A forward on the owner's side is what makes the path direct; see [Measure the sync](#measure-the-sync).

## First boot and the admin token

Start the stack and wait for both services to report healthy:

```bash
docker compose up -d
docker compose ps
```

The first start generates the node identity and the admin token. Every `/api/*` route requires that token as `Authorization: Bearer <token>`, and the web UI asks for it before it shows anything.

Both images are distroless — the backend contains the node's binary and a health probe, the web server contains the `node` runtime and the built bundle, and neither has a shell, `cat` or `ls`. So read the token off the container, not with `docker compose exec`:

```bash
docker compose cp backend:/data/iroh/admin.token ./admin.token
cat ./admin.token
```

`docker compose cp` runs on the daemon and writes the copy as your own user, so it works whatever the container's file ownership is. `./data/admin.token` is mode `0600` and owned by the uid the container runs as: with the image's 65532 a plain `cat ./data/admin.token` answers _permission denied_ and `sudo cat ./data/admin.token` is how you read it in place; when you run the container as yourself, the file is yours and a plain `cat` works.

That is the token of **the node you just started**. It is not the owner's token, and the owner's token will not work here — each node has its own. Paste it into the UI's token gate and the console opens.

The token is bearer-equivalent to full control of this node: anyone holding it can create Spaces, mint invites and grant trust. Treat it like a password. To pin your own value instead of the generated one, set `BACKEND_ADMIN_TOKEN` in the backend's `environment` before the first start.

Confirm the stack is actually serving before you go further:

```bash
# 401 = the proxy reaches the backend and the token gate is on. That is the healthy answer.
curl -s -o /dev/null -w '%{http_code}\n' http://127.0.0.1:3000/api/nodeInfo
```

## Join a Space

Open `http://127.0.0.1:3000`, unlock with the token, and choose **Add from link** (also reachable from the command palette). The form asks for two things:

- **Invite link** — the `kinhive1_…` string from the owner, pasted whole. It is one line; make sure nothing was wrapped or truncated on the way to you.
- **Folder on this device** — where the copy should land, as a path **inside the container**. With the compose file above, the host directory `./sync` is `/sync` in the container, so a Space joined into `/sync/<name>` appears on the host at `./sync/<name>`.

The target must be writable. A path on a read-only mount is rejected before anything is downloaded, with a message naming the mount. Create the directory if you want a specific name:

```bash
mkdir -p ./sync/from-owner
```

then join into `/sync/from-owner`.

Two more things the form will tell you, if they apply:

- If the invite carries a link deadline, the form shows it. An expired link is refused by the owner, and no local setting can revive it — ask for a fresh one.
- A join without a target path succeeds and records the Space, but nothing is downloaded, and there is no sync progress to watch. Always give a target.

## Selective sync

When a published Space is hundreds of gigabytes and you only want part of it, put a `.kinhive-select` file in the **root** of your target folder (`./sync/from-owner/.kinhive-select` on the host when joining `/sync/from-owner`). Do **not** name it `.kinhiveignore` — `.kinhiveignore` means "do not publish" on a source folder, whereas `.kinhive-select` means "do not download" on a mirror.

### Disk budget before you join

Write `.kinhive-select` **before** submitting **Add from link** so the very first sync cycle plans only the subset you chose:

```bash
mkdir -p ./sync/from-owner
cat > ./sync/from-owner/.kinhive-select <<'EOF'
# Mirror everything except raw camera dumps and disk images
+ *
- *.iso
- raw/
EOF
```

Selected-out paths contribute **0 bytes** to the disk-space preflight and are never fetched into `./data/blobs`. Predict disk usage from the **selected** files, not the whole Space:

- When `./data` and `./sync` sit on the **same filesystem** (the default with the compose file above), budget roughly **2× the selected subset** — one copy in `./data/blobs` plus one mirrored copy under `./sync/from-owner` (plus ~0.7 GB once for the two container images).
- When `./data` and `./sync` sit on **separate filesystems** (for example `./data` on internal SSD and `./sync` on an external drive), each filesystem needs roughly **1× the selected subset**.

If the selected subset still exceeds free space on either filesystem, the sync cycle stops before fetching the first blob and reports both the required and available byte counts in `shareSyncProgress`.

### Syntax and supported patterns

`.kinhive-select` is an inclusion list: one rule per line, `+ path` downloads and `- path` does not.

```gitignore
+ photos/
+ docs/a.pdf
- photos/raw/
```

- A `+` naming a **folder** is recursive and open-ended: it covers everything below it, including files the owner publishes later. This is what you want for a folder that keeps growing.
- A `+` naming a **file** is exact: a file published beside it is _not_ downloaded. This is what you want for a hand-picked set.
- The **most specific** matching rule wins — more path segments beats fewer, and on a tie the later rule wins. No directory prunes its subtree, so `- photos/raw/` carves one subfolder out of `+ photos/`, and a later `+` restores a subtree.
- A path no rule names is **not** downloaded.
- A file that does not parse downloads **nothing** (it never falls back to the whole Space), and the error names the offending line. A missing file mirrors the whole Space; an empty one mirrors nothing.

Blank lines and `#` comments are skipped. A rule line must start with `+` or `-`; anything else is a parse error. Unescaped trailing spaces are stripped, `\ ` keeps one, and a `\` inside a rule's path escapes the next character.

Paths are matched against `/`-separated Space-relative paths, and a rule's path uses gitignore globbing:

- A pattern **without** `/` (such as `*.iso`) matches at any directory depth.
- A leading or interior `/` (such as `/archive` or `2024/*.tar`) anchors the pattern to the Space root.
- `*` matches within one path segment, `?` matches any single character, `[abc]` / `[a-z]` / `[!0-9]` / `[^0-9]` match character classes, and `**` spans zero or more directory levels (`docs/**/*.tmp`).
- A trailing `/` (such as `photos/`) names a directory, so the rule covers its whole subtree.

The node exposes the file through `GET`/`PUT /api/shares/<space-id>/selection`, which reports each rule with what it currently matches and the effect of a change. In the browser UI, open the Space's **Folder details** → **Download selection** panel (**Szczegóły folderu** → **Wybór do pobrania** in the Polish UI) to toggle paths in an interactive folder/file tree, edit the synced **Selection file** (**Plik wyboru**) rules directly, and apply changes with **Save selection** (**Zapisz wybór**).

To download **only** one folder out of a huge Space, one rule is enough:

```gitignore
+ projects/2026/
```

### What happens to selected-out paths

Selecting a path out hides its **bytes**, not its **existence**:

- No blob is fetched into `./data/blobs` and no file is created under `./sync/from-owner`.
- The node still syncs the Space document and records each excluded path's metadata (`relativePath`, `contentHash`, `lastSeenRevision`) as `available`. If you see a path in the available list while nothing sits at `./sync/from-owner/<path>`, that is the expected result of `.kinhive-select`, not a broken download.

List every path currently held as metadata-only with:

```bash
curl -s -H "Authorization: Bearer $(cat ./admin.token)" \
  "http://127.0.0.1:3000/api/shares/<space-id>/available"
```

### Changing the selection later without re-joining

Edit or remove `./sync/from-owner/.kinhive-select` directly on the host — **do not re-join and do not restart the containers**. Your own user owns `./sync/from-owner`, so you can create, edit, or delete `.kinhive-select` without `sudo`.

The read-mirror loop ticks every `3` seconds by default (`SYNC_LOOP_INTERVAL_SECS`) and re-reads `.kinhive-select` by content hash at the start of every cycle:

- **Widening the selection** (adding a `+` rule, removing a `-` exception, or deleting `.kinhive-select`) re-plans the previously `available` paths from the local document on the next tick and downloads them automatically — no cursor rewind and no re-join. (If no provider is reachable at that moment, `shareSyncProgress` reports `phase: error` and retries on subsequent cycles once a provider reconnects.)
- **Narrowing the selection** (adding a `-` rule) stops future downloads and updates for matching paths, while **keeping any files already mirrored on disk** untouched.

### Confirming the effect

Run three checks after creating or editing `.kinhive-select`:

```bash
# 1. Cycle reached 'completed'
curl -s -H "Authorization: Bearer $(cat ./admin.token)" \
  "http://127.0.0.1:3000/api/shareSyncProgress?shareId=<space-id>"

# 2. Selected-out paths appear in /available (and disappear from it once re-selected)
curl -s -H "Authorization: Bearer $(cat ./admin.token)" \
  "http://127.0.0.1:3000/api/shares/<space-id>/available"

# 3. Only selected files exist on disk, and ./data/blobs matches the selected size
ls -la ./sync/from-owner
du -sh ./sync/from-owner ./data/blobs
```

### Freeing a mirrored path from disk

A path you have already mirrored can be removed from your disk without dropping it from the selection. The file leaves `./sync/from-owner`, the path keeps its content hash and revision, and nothing is re-downloaded until you ask for it back:

```bash
curl -s -X POST -H "Authorization: Bearer *** ./admin.token)" \
  -H 'Content-Type: application/json' \
  -d '{"shareId":"<space-id>","relativePath":"photos/raw/big.cr3"}' \
  "http://127.0.0.1:3000/api/shareFreePath"
```

The response states how much disk the call actually reclaimed (`freedBytes`) and whether this node still holds the content (`blobRetained`). The blob stays in `./data/blobs` — it is this node's fetch cache, so restoring the path costs no download while it is there. That is a per-node consequence of serving being off by default, not a promise that other peers can fetch the content from you.

Freeing is available on a **read mirror only**. A write-capable Space refuses the call: its watcher publishes a tombstone for a path that disappears from the root, which would delete the file for the owner and every member.

Bring the path back with:

```bash
curl -s -X POST -H "Authorization: Bearer *** ./admin.token)" \
  -H 'Content-Type: application/json' \
  -d '{"shareId":"<space-id>","relativePath":"photos/raw/big.cr3"}' \
  "http://127.0.0.1:3000/api/shareRestorePath"
```

`fetchedFromNetwork` answers `false` when the content came out of your own store. `GET /api/shares/<space-id>/freed` lists every freed path with its hash and revision, so a path you freed stays distinguishable from one the selection never included.

### Reserved-name rule

Only `.kinhive-select` at the **root** of a Space folder is treated as local selection policy:

- It is never selected for download from a peer, so an upstream Space cannot overwrite your local `.kinhive-select`.
- It is skipped during local-extra discovery, so keeping `.kinhive-select` in `./sync/from-owner` never triggers a conflict.
- It is reserved on write-capable Spaces as well, so it is never published to other peers.
- A file with the same name inside a subdirectory (such as `sub/.kinhive-select`) is an ordinary file and syncs normally.

## Verify the sync

Two independent checks. Do both — the first can pass while the second fails, and the second is the one that proves the content arrived.

**1. The node's own progress.** Watch the phase move through its values:

```bash
curl -s -H "Authorization: Bearer $(cat ./admin.token)" \
  "http://127.0.0.1:3000/api/shareSyncProgress?shareId=<space-id>"
```

`phase` runs `queued` → `discovering-local-state` → `fetching-manifest` → `applying-plan` → `completed`, or ends at `error` with `isError: true` and a `message`. `processedItems` and `totalItems` count files. A `404` means no progress exists for that id — either the id is wrong, or the Space was joined without a target path and never started syncing.

The space id is the `id` in the join response, and it is also shown in the UI's folder details. `GET /api/sharesList` lists every Space this node knows with its `id` and `rootPath`.

**2. The file on disk, by checksum.** This is the check that matters. Compare a file in the owner's Space against the same relative path under your target:

```bash
sha256sum ./sync/from-owner/<file>          # macOS: shasum -a 256 ./sync/from-owner/<file>
```

The two digests must match. A `completed` phase with `processedItems: 0` is not proof of anything — it is what a Space with nothing new to fetch reports.

**Use a file of at least a few megabytes for this check.** Iroh inlines small blobs: a file of a few bytes is stored inside the blob database rather than as a separate blob file, so it can appear in the target with no wire transfer at all. A 26-byte file proves the metadata path, not the content path. If you want to confirm a real transfer happened, also check that the node's blob store grew by roughly the file's size:

```bash
du -sh ./data/blobs
```

The blob store keeps its own copy of what it fetched, so it grows by roughly the size of the synced content — that is where the "two copies" disk estimate comes from.

## Measure the sync

Before measuring throughput, check **which path** carries the traffic. The peers API reports it:

```bash
curl -s -H "Authorization: Bearer $(cat ./admin.token)" \
  "http://127.0.0.1:3000/api/sharePeers?shareId=<space-id>"
```

Each entry carries `connectionPath` (`direct`, `relay` or `unknown`), `syncState`, `transferDirection` and `capability`. The UI shows the same values in the folder's peer list.

**A `relay` path measures the relay, not the product.** When two peers cannot reach each other directly, traffic falls back to a shared relay server, and the public relay rate-limits large transfers — a big file over a relay can stall or fail where the same file over a direct path succeeds. That is a network prerequisite, not a defect to report: the fix is a reachable or forwarded UDP port on the **sharer's** side, so the peers can establish a direct path.

So: check `connectionPath` first, and record it with the number. A throughput figure without the path beside it is not a measurement.

To measure, note the wall-clock time from the redeem to the `completed` phase, and the bytes that moved:

- **Bytes** — the size of the synced content (`du -sb ./sync/<target>`; macOS: `du -sk` prints 1 KiB blocks, multiply by 1024), or the growth of `./data/blobs`. Report which one you used; they are not the same number, because the blob store keeps its own copy.
- **Wall clock** — from the join request to `phase: completed`. Say whether the clock started at the click or at the first `applying-plan` poll, and whether you polled by hand.
- **Path** — `connectionPath` at the moment of the transfer, from the endpoint above.
- **Shape** — how many files, their total size, and the largest single file. One 60 MB file and six hundred small files are different workloads and should not be compared.

A rough figure is fine. The point is a number someone can reproduce, not a benchmark.

## Report back

A useful report answers these, in this order:

1. What you ran: the two image tags, the host OS, and whether the stack came up on the first try.
2. What you joined: the Space's size and file count, and the target path shape (not the path).
3. What you measured: bytes, wall clock, and `connectionPath`.
4. What went wrong, by step number in this document, with the exact message you saw.

**Never put infrastructure data in a report.** No hostnames, IP addresses, port numbers, URLs, file paths, invite strings, node ids or file contents — in a GitHub issue, a chat message or a screenshot. All of those identify a node or grant access to it. Describe the shape instead: "a laptop on a home network", "a relay path", "a 60 MB file". If a maintainer needs a specific value to reproduce something, they will ask for it in a private channel.

Redact before you paste: a screenshot of the UI can carry the node id and the folder paths, and a terminal capture can carry the invite string.

## Troubleshooting

**The pull is denied or unauthorized.** The registry login is missing or your account has not been granted read access to the packages. See [Getting the images](#getting-the-images). A public repository does not make its packages public.

**The token is rejected.** You are pasting a token for the wrong node. The one this node wants is the `admin.token` in its own `./data` directory — copy it out as shown in [First boot and the admin token](#first-boot-and-the-admin-token). If you set `BACKEND_ADMIN_TOKEN`, that value wins over the file.

**`cat ./data/admin.token` says permission denied.** The file is `0600` and owned by the uid inside the container, which is 65532 unless you set `KINHIVE_BACKEND_UID`. Read it with `sudo`, or copy it out as your own user with `docker compose cp backend:/data/iroh/admin.token ./admin.token`.

**The join is refused as read-only.** The target path sits on a mount the container sees as read-only. Pick a path under `./sync`, which the compose file mounts writable.

**The join succeeds but nothing downloads.** No target path was given. Remove the Space and join again with a path under `/sync`.

**`phase: error` with a message about providers.** Read the message — it names the failure class and the providers that were tried. If `connectionPath` is `relay`, see [Measure the sync](#measure-the-sync) first: a relay-only pair throttles large files.

**The UI is unreachable from another machine.** The port is published on `127.0.0.1` by default. See [Reaching the UI from another machine](#reaching-the-ui-from-another-machine), and prefer an SSH tunnel over publishing the port.

**Nothing survives a restart.** The state lives in `./data`. If that directory is not the one the container mounts at `/data/iroh`, a recreated container starts with a fresh identity and a new token. Check the `volumes` block before assuming the node lost its data.
