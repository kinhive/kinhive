# Analysis: minimal production images and a separate test-image flavor

## Status

- State: Active
- Readiness: implemented in this change; this file records the settled forks, the measured
  surface and the constraint that shapes the file layout.
- Source: #513 (follows #502 / #508, which moved both containers to a non-zero uid).

## Business Input

The uid moved; the surface did not. Measured inside `ghcr.io/kinhive/kinhive-web:sha-d95bb33`
(the image the `latest` tag resolved to before this change):

| Question                                | Answer                                                                                                                                                               |
| --------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Base of the production web image        | `node:26-slim` — a full Debian userland                                                                                                                              |
| Base of the production backend image    | `gcr.io/distroless/cc-debian13:nonroot` — no shell                                                                                                                   |
| setuid/setgid binaries in the web image | **11** (`find / -xdev \( -perm -4000 -o -perm -2000 \) -type f`): `/usr/bin/{su,mount,umount,passwd,chsh,chfn,chage,gpasswd,newgrp,expiry}`, `/usr/sbin/unix_chkpwd` |
| Runtime flags on either service         | none — no `no-new-privileges`, no `cap_drop`, no `pids_limit`                                                                                                        |

`su` and `mount` are the two that matter: with the default capability set and no privilege guard,
code execution inside the internet-facing web container starts a `su` binary away from a second
identity, and a fork bomb has nothing bounding it.

The web runtime's own dependencies are pure JavaScript (`dotenv`, `ripple`, `zod`,
`@tanstack/query-core`), so nothing compiles at install time and the production dependency tree can
be produced in the build stage and copied into a minimal base.

## Decisions taken

**D1 — The production web base is `gcr.io/distroless/nodejs26-debian13:nonroot`.** Same vendor and
OS family as the backend runtime (`cc-debian13`), glibc, a stable tag name, and the Node major the
repository already pins (`.nvmrc` = 26; the image reports `v26.13.1`). Chainguard's `node` image
would win on signature/SBOM-first supply chain, but it means a second registry with rolling tags
for one image — worth it only if the backend moves too.

**D2 — Tags stay pinned, not digests.** `scripts/check-image-pins.sh` keeps release digests off the
repository on purpose (a host records the digest it runs). A digest on a _base_ image would demand
a bump commit per rebuild for no deployment guarantee.

**D3 — Two sibling runtime stages per Dockerfile, production LAST.** `runtime` is what a release
publishes and what a bare `docker build` produces; `runtime-dev` is what the compose-e2e rig and
the tests build. Production last means the GHCR publish path, the devcontainer-free `docker build`
and the deploy all keep producing the minimal image without a `--target` anyone must remember.

**D4 — The dev flavor is a thin layer over the same build output.** Both flavors copy the same
`/out` from the builder (`pnpm deploy --filter @kinhive/web --prod /out`), so the file set a test
runs is the file set production runs; only the base differs (`node:26-slim`, busybox shell in
`cc-debian13:debug-nonroot`). A second install path in the runtime stage would let the flavors
diverge and hide exactly the class of defect the dev flavor is meant to keep testable.

**D5 — The web uid default moves to 65532.** The distroless base has no `node` account, so
`KINHIVE_WEB_UID` (compose and the `kinhive` role) defaults to the image uid. The web container
mounts nothing, so no ownership handoff is involved.

**D6 — The file layout stays `/app/packages/web`.** `scripts/hot-patch.sh` ships
`app/packages/web/{src,public}` into the running container with `docker cp`; keeping WORKDIR where
the pre-distroless image had it means the hot-patch path still replaces the served files, and the
production image is not silently immune to it.

**D7 — Tests must not run only the dev flavor.** A production-only regression — a missing file, a
missing CA bundle, the wrong entrypoint argument, a capability the app actually needed — is
invisible to a rig that runs `node:26-slim`. `scripts/smoke-prod-images.sh` builds both `runtime`
stages and boots the pair with the real healthchecks.

## Costs and risks accepted

- The production images are built twice per CI run that touches a container input (e2e runs the dev
  flavor, the smoke runs production). The Docker-layer cost is paid only on that scope.
- `cap_drop: ALL` is a flag, not a code change: the backend binds `20123/udp` and `46815/tcp` and
  the web container binds `3000`, all unprivileged, and neither chowns anything at start.
- `read_only: true` is deliberately **not** part of this change: `scripts/hot-patch.sh` writes the
  binary into the running container with `docker cp`, which a read-only rootfs refuses. Resolving
  that is a different design question (its own card).

## Confronting the change with the shipped gates

- `specs/deployment-security.md` § "Container Runtime Identity" (CONTAINER-001) named the old web
  base and uid; its statement is corrected here rather than left to drift.
- The new invariant (CONTAINER-002) is bound to the topology test that reads both Dockerfiles and
  both compose files, because a prose statement with no bound test is not enforced by anything.
- `scripts/deploy-gate.sh` probed the API with a bare `node` inside the web container. Without the
  path variable the gate would fail on every production deployment — the check that proves a host
  is healthy would read as a broken host.
