# REASONS Canvas: Read-only root filesystems and an image-based hot-patch

## Linked Work Items

- #514 — User Story 514, read-only root filesystems for the application containers (`verify:live`)
- Analysis — `spdd/analysis/GH-514-202611191034-[Analysis]-read-only-rootfs-and-image-hot-patch.md`
- Decision — [issue comment](https://github.com/kinhive/kinhive/issues/514#issuecomment-7004301048):
  option (a), hot-patch ships a host-built image from the recorded release digest

## R — Requirements

### Goal

Both application containers run on a read-only root filesystem, and the primary deploy path ships
an image instead of writing into a running container, so no file a process writes there survives a
restart.

### In Scope

- `read_only: true` and `tmpfs: ["/tmp:size=64m,mode=1777"]` on `backend` and `web` in
  `docker-compose.prod.yml`.
- `scripts/hot-patch.sh` rebuilt around a host-side image build; the host side split into
  `scripts/hot-patch-remote.sh` and reachable locally with `--local <dir>`.
- `KINHIVE_BUILD_SHA` passed into the musl build, verified in the produced binary.
- `scripts/deploy-gate.sh` accepting a recorded `sha256:<image id>` for `images` and `binary`.
- `scripts/smoke-prod-images.sh` asserting the read-only property on a first boot.
- `CONTAINER-003 (MUST)` in `specs/deployment-security.md` and the regenerated
  `specs/invariants.md`.
- `docs/10-deployment.md` § Fast iteration reconciled with the decision.

### Out of Scope

- The `proxy` (Caddy) service; seccomp, AppArmor, `userns-remap`.
- The dev/test image flavor and the compose-e2e rig: a read-only rootfs is production-only.

### Acceptance Criteria

Every `## Verification` step of #514, with the local half proved here: both services boot on an
empty volume under the flag, a `docker cp` into either container is refused, the loop builds and
records image IDs, recreates, and the gate passes on a `sha256:` reference with no `binary` WARN.

## E — Entities

```mermaid
classDiagram
    class ReleaseRecord {
      +string backend_image
      +string web_image
      +string tag
    }
    class DeploymentEnv {
      +string KINHIVE_BACKEND_IMAGE
      +string KINHIVE_WEB_IMAGE
    }
    class HotPatchImage {
      +string base_digest
      +string build_sha
      +string image_id
    }
    ReleaseRecord --> HotPatchImage : base
    HotPatchImage --> DeploymentEnv : recorded as
```

## A — Approach

1. Build locally: musl backend with `KINHIVE_BUILD_SHA`, vite bundle for the web; stage
   `backend/{kinhive-backend,sql/migrations}` and `web/{src,public}`.
2. Ship the stage (`scp` via `tar`, or use it in place with `--local`).
3. On the host: resolve the recorded release digest, `docker build` one image per service
   (`FROM <digest>` + the staged files; migrations land at the binary's compiled manifest path).
4. Rewrite `KINHIVE_BACKEND_IMAGE` / `KINHIVE_WEB_IMAGE` in `.env` with the image IDs.
5. `docker compose up -d`, wait for both healthchecks, probe `/api/nodeInfo`, run the gate.

## S — Structure

- `scripts/hot-patch.sh` — operator-machine half: build, stage, transport, target selection.
- `scripts/hot-patch-remote.sh` — host half: base resolution, image build, record, recreate, verify.
- `docker-compose.prod.yml` — the flags; `specs/deployment-security.md` — the contract;
  `packages/web/src/deployment-topology.test.mts` — the static binding of the contract.

## O — Operations

`scripts/hot-patch.sh <host|all|--local <dir>>`; `scripts/smoke-prod-images.sh`;
`pnpm test:ci`; `pnpm test:prod-images` (manual, heavy).

## N — Norms

English in the repository; comments describe the present. No host identifiers in the repo. The
existing `SPEC`-ID convention for the new invariant. Commit carries `Story: #514` and
`SPDD: full`.

## S — Safeguards

- A host that records no release digest (or records only a previous hot-patch ID) refuses the
  deploy; `:latest` is never a base.
- Missing build stamp in the binary fails the build instead of shipping `dev`.
- The gate runs after the recreate; a failing gate fails the script.
- The smoke asserts the runtime property, so a compose regression cannot hide behind a green boot.
