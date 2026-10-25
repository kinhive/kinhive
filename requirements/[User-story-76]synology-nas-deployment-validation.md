# User Story 76: Synology NAS deployment validation (first self-host)

## Status

State: Defined
Readiness: Ready to plan and execute as the first real self-hosted deployment. Depends on Story 72 (owner-only web access) being implemented first, since the NAS will need a safe way to reach the UI without exposing it raw to the internet.
Related: Story 71 (cross-OS path policy), Story 72 (owner-only web access), Story 73 (Windows/macOS, deferred), `docs/10-deployment.md`

## Story

As the owner of a Synology NAS, I want to run Kinhive on it as my own first real self-hosted deployment, sharing a directory that is mounted **read-only** for safety, so that I can validate the NAS code path (which has never been tested) before offering the product to any external user.

## Problem

- Everything shipped and tested so far targets the mikr.us VPS deployment (Ubuntu, apt, `network_mode: host`, fixed port numbers documented for that environment). **Synology has never been tested.**
- Synology's `Container Manager` (Docker UI) differs from a plain `docker compose` on Ubuntu in networking, storage layout, port publishing, and filesystem behavior. None of this is covered by `docs/10-deployment.md`.
- The user wants to mount the shared source path **read-only** as a safety measure (the NAS holds data that matters; a bug in Kinhive must never be able to write to or corrupt the source). This use case — a read-only SOURCE share, not just a read-only mirror target — is not currently validated:
  - `packages/backend/src/fs/watcher.rs:449` and `packages/backend/src/services/share_service.rs:141` both call `create_dir_all(&root_path)` on the source path at startup. This is a no-op when the directory already exists, so it should succeed on a read-only mount — but this has not been tested on a real read-only mount.
  - Nothing currently guarantees the watcher, share-creation flow, or any other code path never attempts to write into the source path (e.g. a temp file, lock file, xattr probe, or metadata sidecar). This must be verified before trusting the NAS with data that matters.
- Synology filesystem specifics that Story 71's cross-OS work assumes may not hold here: Synology DSM uses ext4 or btrfs depending on the model/volume type; shares are often also exposed via SMB to Windows/macOS clients, which brings in the case-insensitivity/Unicode concerns from Story 71 earlier than expected.

## Desired Outcome

- A tested, documented deployment path for Synology DSM `Container Manager` (or `docker compose` via SSH if DSM's UI is too limiting), covering: creating the container(s), volume mounts, port publishing, restart policy, and log access.
- A validated read-only source-share configuration: the shared path is mounted read-only into the container (or its permissions are restricted so Kinhive cannot write to it), and the backend is verified to never attempt a write to that path under any operation (initial scan, watcher event, share join, conflict resolution).
- A clear spec statement (in `specs/watcher-behavior.md` or a new `specs/nas-deployment.md`) stating the read-only-source guarantee as a MUST with a bound test, not just an observed coincidence.
- A verified HTTPS/auth entry (from Story 72) working from the NAS's network context (which may be behind home NAT/CGNAT, unlike the mikr.us VPS which has a routable IPv4 via NAT port forwarding).
- A step-by-step runbook (`docs/11-synology-deployment.md` or extending `docs/10-deployment.md`) that a non-developer could follow.

## Migration Plan

1. **Implement Story 72 first** (owner-only web access) — without a safe auth entry, a NAS deployment on a home network (likely exposed via the router's port forwarding or mikr.us-style subdomain) is risky from day one.
2. **Audit the code for writes to the source path.** Grep every `fs::write`, `File::create`, `create_dir`, `set_permissions`, `xattr`-setting call in the watcher/share-creation/conflict-resolution paths and confirm none target the shared source root. Fix any that do (or wrap them in a `if !read_only_source` guard) and add a test asserting the source directory's mtime/permissions are unchanged after a full sync cycle.
3. **Add a read-only-source test:** mount a directory read-only (or run the test in a mode that makes writes fail), create a share from it, trigger a full scan + join + conflict resolution, and assert zero write attempts (via `strace`, a filesystem mock, or asserting no error and no mtime/permission change).
4. **Deploy on the real Synology NAS** using Container Manager, with the shared path mounted read-only (either via DSM's read-only share settings, a read-only bind mount, or `chmod a-w` inside the container's view of the mount).
5. **Test the full loop from the NAS**: share a directory read-only, join from a second peer (e.g. the mikr.us-hosted nodes or a laptop), verify content syncs, verify nothing is written back to the source, verify the auth entry (Story 72) is reachable and safe from outside the home network.
6. **Write the runbook** with Synology-specific screenshots/steps (Container Manager UI, volume configuration, port settings) and the read-only setup.
7. **Decide and document** what happens when Kinhive runs on Synology and a share is also exposed via SMB to a Windows/macOS client that writes to it concurrently (this touches Story 71's collision/aliasing work and may need its own follow-up).

## Verification

- Deployment runbook is executed end-to-end on the actual NAS hardware (not a simulated VM) and results in a working, reachable, authenticated Kinhive node.
- A filesystem-level test proves zero writes to the read-only source path across a full sync lifecycle (scan, watcher, join, conflict resolution, restart).
- `strace`-based or equivalent syscall-level assertion confirms no `open(..., O_WRONLY|O_RDWR|O_CREAT)` against the source root during the test run.
- The auth entry (Story 72) is verified reachable from outside the home network and unauthenticated access is refused.

## Risks

- **Data safety is the whole point of the read-only mount.** If any code path writes to the source, the safety property is broken silently. This must be verified at the syscall level, not just by "it didn't error".
- **Synology DSM variance:** behavior differs across DSM versions and models (ext4 vs btrfs, Container Manager versions). What works on one NAS may not work on another.
- **Home network NAT/CGNAT:** unlike mikr.us (which gives a routable IPv4 via NAT'd ports), a home NAS may be behind CGNAT with no easy inbound path. This affects Story 72's feasibility and may require a tunnel (Tailscale/WireGuard) instead of a direct subdomain.
- **SMB concurrency:** if the same share is also mounted via SMB and modified by a Windows/macOS client, Kinhive's watcher may race with external writes in ways not covered by current tests.

## Out of Scope

- Windows/macOS as Kinhive client platforms (Story 73, deferred).
- Making Kinhive a first-class DSM package (`.spk`) — this is a Docker-based deployment, not a native DSM app.
- Multi-NAS or multi-user deployment.

## Acceptance Criteria

1. **Given** a Synology NAS with Container Manager
   **When** the documented deployment runbook is followed
   **Then** a working Kinhive node is running with a read-only source share, reachable and authenticated, without any undocumented manual steps.

2. **Given** a read-only mounted source directory
   **When** Kinhive performs a full sync lifecycle (initial scan, watcher start, share join, conflict resolution, restart)
   **Then** no write, create, or permission change is attempted against the source directory — verified by syscall-level inspection, not just absence of errors.

3. **Given** the same read-only source
   **When** a second peer joins the share
   **Then** content syncs correctly to that peer, and the source directory's inode metadata (mtime, permissions, xattrs) is byte-for-byte unchanged after the operation.

4. **Given** the deployment
   **When** the web UI is accessed from outside the home network
   **Then** the Story 72 auth gate is enforced (unauthenticated access refused).

5. **Given** the runbook
   **When** a developer familiar with Docker but not with Synology follows it
   **Then** they can reproduce the deployment without asking clarifying questions.
