# Synology NAS deployment

How to run Kinhive on a Synology NAS with DSM `Container Manager`, sharing a directory
that is mounted **read-only** so a bug in the product can never modify the data it publishes.

> **Status: code path verified, hardware path unverified.**
> The read-only-source half is covered by automated tests in this repository
> (`packages/backend/tests/read_only_source.rs`) and by
> `specs/watcher-behavior.md` § "Read-Only Source Roots".
> Every step that depends on DSM itself — `Container Manager` project handling, DSM
> reverse proxy, firewall, SMB behaviour — is marked **(unverified)** and has not been run on a
> real NAS. Do not present its expected output as measured.

## What this deployment is

One Kinhive node on the NAS, publishing one or more shared folders. The folders are mounted
into the backend container read-only, which puts the Space in **publishing-only mode**: the
watcher publishes local content to peers and the node never writes remote content back. See
`specs/watcher-behavior.md` § "Read-Only Source Roots" for the guarantee and its test.

A writable mount keeps the normal bidirectional behaviour (remote peers' changes are applied
into that directory). Choose the read-only mount unless you explicitly want that.

This guide assumes a single NAS behind a home router; a second peer (a laptop, or the VPS
deployment from `docs/10-deployment.md`) is enough to validate the sync path.

## Prerequisites

- DSM 7.2 or newer with the `Container Manager` package (DSM 7.1 and older ship `Docker`; the
  UI differs — not covered here).
- An administrator account that can use `Container Manager` and SSH.
- A shared folder holding the data to publish, and a second shared folder for the stack's state
  and compose files (`/volume1/docker/kinhive` by convention).
- A **separate** shared folder for the backend's own state (the event store, blob store, doc
  store and node identity). Do not put it inside the published share.

## 1. Prepare the published folder

1. `Control Panel` → `Shared Folder` → create or pick the folder to publish, e.g.
   `nas-share`. **(unverified)**
2. Give the account that runs the container **read-only** access to it if you also want the
   shared-folder ACL to enforce this — the read-only bind mount below is the guarantee that
   matters, because it applies to every process in the container regardless of DSM ACLs.
   **(unverified)**

Keep the folder writable from your own workstation through SMB if you want to drop files into
it; the container's view is read-only even when yours is not.

## 2. Create the state folder

```
/volume1/docker/kinhive/
├── docker-compose.yml
├── .env
└── data/            # the backend's own state, one volume
```

The `data/` directory becomes the container's `/data/iroh`: it holds `secret.key` (the node
identity), `admin.token`, `tickets.sqlite3` and the blob/doc stores. Back it up as one unit —
grants and entitlements are bound to the identity in `secret.key`.

## 3. Compose file

Copy `docker-compose.prod.yml` from this repository into `/volume1/docker/kinhive/` and add
the published folder as read-only mounts on the `backend` service:

```yaml
services:
  backend:
    volumes:
      - backend-data:/data/iroh
      - /volume1/nas-share:/shares/nas-share:ro
```

`:ro` is the whole guarantee at the mount level. Mount the same path **without** `:ro` only if
you want the node to write remote peers' content into it.

Replace the named volume with the bind mount to `./data` from step 2, so the state sits in the
folder you back up with DSM:

```yaml
volumes:
  - ./data:/data/iroh
  - /volume1/nas-share:/shares/nas-share:ro
```

`./data` must be owned by the container user and writable. The backend image runs as a
non-root user; if you see permission errors at startup, set the ownership of `./data` to that
uid instead of loosening permissions on the shared folder. **(unverified)**

## 4. Environment

`.env` next to the compose file. Only the ports and the admin token matter here:

```dotenv
IROH_BIND_PORT=20123
WEB_PORT=3000
WEB_HOST=127.0.0.1
BACKEND_ADMIN_TOKEN=<long random token>
RUST_LOG=info
```

- `IROH_BIND_PORT` is **UDP**. Peers reach this node on it; it must be forwarded on the router.
- `WEB_PORT` is TCP. Keep `WEB_HOST` on loopback and put a TLS-terminating proxy in front of it
  (§ 6) — the web UI must never be served over plain HTTP to another machine.
- `BACKEND_ADMIN_TOKEN` pins the API token. Leave it empty to have the backend generate
  `data/admin.token` on first boot.

## 5. Start the stack

### Route A — `Container Manager` project (`Project` → `Create`)

1. `Container Manager` → `Project` → `Create`, name `kinhive`, path
   `/volume1/docker/kinhive`, source "Use existing docker-compose.yml". **(unverified)**
2. Enable "Start the project automatically when the system boots" — this is the restart policy
   of the stack on DSM. **(unverified)**
3. Container Manager refuses read-only bind mounts in some versions; if the project fails to
   start with a mount error, use route B and check the log. **(unverified)**

### Route B — SSH

```bash
ssh <admin-user>@<nas>
cd /volume1/docker/kinhive
sudo docker compose up -d
```

`sudo docker compose` (not `docker-compose`) is what DSM 7.2 ships. **(unverified)**

## 6. HTTPS and authentication (Story 72)

The web UI needs an authenticated HTTPS entry on the LAN; the backend's API stays on loopback
and keeps requiring the admin token.

Option 1 — the repository's Caddy profile (what the VPS deployment uses): run the stack with
`--profile proxy` and publish `WEB_PORT`; Caddy answers with an HTTP basic-auth challenge and
injects the admin token upstream. Requires `Caddyfile` and `secrets/admin_token` next to the
compose file, as `docs/10-deployment.md` § "Owner-only web access" describes. **(unverified)**

Option 2 — DSM's own reverse proxy: `Control Panel` → `Login Portal` → `Advanced` →
`Reverse Proxy` → source `HTTPS` on a local port, destination `HTTP` `127.0.0.1:3000`, and a
certificate from `Control Panel` → `Security` → `Certificate` (Let's Encrypt needs the NAS
reachable from the internet on port 80/443 for the challenge — in a home NAT that is a
port-forward decision you have to make). DSM's reverse proxy adds no authentication of its own,
so pair it with option 1 or another forward-auth.
**(unverified)**

Do not expose the backend's API port to the LAN or the internet. It has no transport security
and its only control is the admin token.

## 7. Publish a read-only share

1. Open the web UI over HTTPS and create a Space with the root path inside the container, e.g.
   `/shares/nas-share`. The UI validates the path; a read-only mount is accepted.
2. The Space reports **publishing-only**: `GET /api/shareSyncProgress?shareId=<id>` returns
   `phase: completed`, `isError: false` and the message `Read-only source root: publishing
local changes only; remote changes are not applied`. No read-mirror loop runs for it.
3. Create an invite (Read) and redeem it on a second peer. Its content must arrive there;
   nothing is written back into `/volume1/nas-share`.

## 8. Verification checklist

Run these on the NAS after the first boot. Expected results are what the code does today; the
Synology-specific parts are unverified until a hardware run happens.

| Check                     | Command                                                                          | Expected                                                                  |
| ------------------------- | -------------------------------------------------------------------------------- | ------------------------------------------------------------------------- |
| Stack is up               | `sudo docker compose ps`                                                         | `backend` and `web` running, both healthy                                 |
| API gate is on            | `curl -s -o /dev/null -w '%{http_code}' http://127.0.0.1:3000/api/nodeInfo`      | `401` (the web proxy reaches the backend and the admin token is enforced) |
| Read-only mount is real   | `sudo docker inspect -f '{{json .Mounts}}' $(sudo docker compose ps -q backend)` | the published folder listed with `"RW": false`                            |
| Node identity persists    | restart the stack, then compare `data/secret.key` before and after               | identical file; peers keep their grants                                   |
| Publish works             | add a file to the shared folder from your workstation, watch the peer            | the file appears on the peer                                              |
| Nothing is written back   | `find /volume1/nas-share -newer <a file you touched> -type f` after a full sync  | only files you created yourself                                           |
| Source metadata unchanged | `stat -c '%n %s %Y %a' <file-or-folder>` before and after a sync cycle           | unchanged                                                                 |

The automated proof of the "no write" guarantee is in this repository, not on the NAS:
`packages/backend/tests/read_only_source.rs` runs the whole lifecycle (scan, watcher, create,
join, conflict resolution, restart, share removal) under a syscall probe and fails on any
mutating call under the source root.

## 9. Operations

- **Logs**: `sudo docker compose logs -f backend`; the publishing-only decision is logged as
  `share root is read-only; publishing only` at `info`.
- **Restart policy**: DSM's project auto-start (route A) or `restart: unless-stopped` from the
  compose file (route B). Both survive a NAS reboot. **(unverified for route A)**
- **Updates**: `sudo docker compose pull && sudo docker compose up -d`. A read-only source never
  needs a re-index after an update; the watcher restores it at startup.
- **Backup**: `data/` (identity, tickets, event store) and the published folder are separate
  concerns; back up `data/` with the NAS's own snapshot tooling.

## 10. Known limits and follow-ups

- **SMB concurrency**: if the same folder is also shared over SMB and a Windows/macOS client
  writes into it, the watcher sees those writes as ordinary local changes and publishes them.
  Case-insensitive and Unicode collisions between such clients are the cross-OS work of Story
  71 (#186); two clients creating `Report.txt` and `report.txt` from different machines is not
  yet covered by a test.
- **DSM variance**: ext4 and btrfs volumes behave differently for the name probe
  (`FsCapabilities::probe`), and `Container Manager` differs across DSM versions. Record the
  DSM version and volume type in the run when you validate it.
- **Home NAT / CGNAT**: without a forwarded UDP port the node falls back to relaying, which
  still syncs but through a relay. A tunnel (Tailscale/WireGuard) is the alternative when
  inbound ports are impossible; it is not covered by this guide.
- **Hardware validation**: acceptance criteria 1, 4 and 5 of issue #191 (a working, reachable,
  authenticated node deployed by following this guide) need the real NAS and are not claimed
  by the code-side change.
