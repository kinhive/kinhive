# REASONS Canvas: minimal production images and a separate test-image flavor

## Linked Work Items

- #513 — this story (`type:story`, `verify:live`).
- #502 / #508 — the non-zero uid this one builds on.
- `specs/deployment-security.md` § "Container Runtime Identity", § "Container Surface" (CONTAINER-002).
- `spdd/analysis/GGQPA-029-202611161440-[Analysis]-minimal-production-images.md` — the measured
  surface and the forks.

## R — Requirements

### Goal

The production pair carries only what the application needs, and the test rig runs a flavor it can
inspect — so code execution in the internet-facing web server finds no shell and no setuid binary,
while the dev/test loop keeps the tools it needs and a test still exercises the production images.

### In Scope

- Web production image on `gcr.io/distroless/nodejs26-debian13:nonroot`; `runtime-dev` on
  `node:${NODE_VERSION}-slim`.
- Backend `runtime-dev` on `gcr.io/distroless/cc-debian13:debug-nonroot`; `runtime` unchanged and
  last.
- `docker-compose.prod.yml`: `no-new-privileges`, `cap_drop: [ALL]`, `pids_limit: 256` on both
  application services; web command `["src/server.mts"]`; exec-form healthcheck on
  `/nodejs/bin/node`; `KINHIVE_WEB_UID` default 65532 (compose and the `kinhive` role).
- `scripts/deploy-gate.sh`: the in-container API probe reads the node path from `KINHIVE_NODE_BIN`
  (default `/nodejs/bin/node`).
- `scripts/smoke-prod-images.sh`: build both production images, boot the pair, assert health and
  `/api/nodeInfo` 401 through the web port.
- Spec invariant CONTAINER-002, the topology-test assertions that pin it, and the runbooks.

### Out of Scope

- `read_only: true` (collides with `scripts/hot-patch.sh`'s `docker cp`; its own card).
- Custom seccomp, `userns-remap`, the third-party Caddy service, the devcontainer image.
- Resource limits beyond `pids_limit` (a hard `mem_limit` turns a slow leak into an OOM kill).

## E — Entities

| Entity                                                | Change                                                                                              |
| ----------------------------------------------------- | --------------------------------------------------------------------------------------------------- |
| `packages/web/Dockerfile`                             | `builder` gains `pnpm deploy --prod /out`; `runtime-dev` (node slim) + `runtime` (distroless, last) |
| `packages/backend/Dockerfile`                         | `runtime-dev` (debug distroless) beside `runtime` (nonroot, last)                                   |
| `docker-compose.prod.yml`                             | flags, web command, healthcheck path, web uid default                                               |
| `docker-compose.yml` (e2e rig)                        | `target: runtime-dev` on all four services                                                          |
| `infra/roles/kinhive/defaults/main.yml`               | `kinhive_web_uid: 65532`                                                                            |
| `scripts/deploy-gate.sh`                              | `KINHIVE_NODE_BIN` path variable for the API probe                                                  |
| `scripts/smoke-prod-images.sh`                        | new production smoke                                                                                |
| `specs/deployment-security.md`, `specs/invariants.md` | CONTAINER-002 and its index row                                                                     |
| `packages/web/src/deployment-topology.test.mts`       | `container surface` assertions; web uid/base tests updated                                          |
| `docs/10`, `docs/11`, `docs/12` (+ `pl`)              | images, uid, healthcheck path, flags                                                                |

## A — Approach

Production is the LAST stage so an untargeted build keeps producing the release image; the dev
flavor is a sibling that copies the same `/out`, so the two flavors differ only in their base.
The web file layout stays at `/app/packages/web` because `scripts/hot-patch.sh` ships into that
path.

## S — Structure

```
builder ──┬─> runtime-dev  (node:26-slim | cc-debian13:debug-nonroot)   ← e2e rig, tests
          └─> runtime      (distroless nonroot, LAST)                   ← GHCR publish, deploys
```

## N — Norms

- `specs/deployment-security.md` CONTAINER-001/002 are the contract; the topology test and
  `scripts/smoke-prod-images.sh` are what enforce it.
- Repository text is English; the Polish joiner guide mirrors the English one.

## S — Safeguards

- AC9 mutation check: reverting the web base, the `cap_drop` block or the healthcheck path each
  fails the topology test (2 / 1 / 1 failing tests respectively).
- The smoke script fails when a production image cannot boot or answer, and dumps `compose ps` plus
  both log tails so the failure names the missing piece.
- `pnpm check:image-pins` stays green: no digest was added; the Caddy pin is untouched.

## Acceptance

1. `pnpm --filter @kinhive/web exec vitest run src/deployment-topology.test.mts` green.
2. `bash scripts/smoke-prod-images.sh` green: production pair healthy, `/api/nodeInfo` 401, `/` 200.
3. `pnpm check:spec-links`, `node scripts/check-invariants.mjs --check`, `pnpm check:image-pins`,
   `pnpm check:compose-logging`, `pnpm test:scripts` green.
4. Live (after merge, on a real host): `docker inspect` shows the flags; healthcheck green with no
   `node` on PATH; `scripts/deploy-gate.sh` passes; `scripts/hot-patch.sh` still replaces the
   backend binary; the node keeps the identity in `data/secret.key`.
