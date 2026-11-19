# Analysis: Read-only root filesystems and an image-based hot-patch

## Business Input

Source: GitHub issue #514, "read-only root filesystems for the application containers", and the
decision comment it links (`#issuecomment-7004301048`).

- **Today:** the production pair runs with `no-new-privileges`, `cap_drop: ALL` and `pids_limit`,
  but on a writable root filesystem. `scripts/hot-patch.sh` — the repository's primary deploy path
  — copies the freshly built binary into the running container with `docker cp` and restarts it, so
  a modified `/usr/local/bin/kinhive-backend` would survive every restart as well as the deploy that
  put it there. That copy is the one write `read_only: true` refuses.
- **Decision (recorded, not re-opened):** option (a) — hot-patch ships a host-built image. Option
  (c), a writable host mount at the binary path, is rejected because it keeps exactly the file an
  attacker would persist (and would shadow `health-probe`); option (b), read-only on the web only,
  is rejected because the backend holds the node identity and its binary is the one hot-patch
  replaces.
- **Why now:** beyond the hardening, an image-based hot-patch makes the host's record honest. Today
  the gate reports `binary WARN` after every hot-patch and the recorded digest no longer describes
  the running code.

## Linked Work Items

- #514 — this story (`verify:live`: the property is proved on a host by a separate Verify card).
- #513 / `GGQPA-029` — production and dev images share one build output and differ only in base;
  production is the last stage. That is the constraint the image build reuses.
- `docs/10-deployment.md` § Fast iteration — the section that called hot-patch a development
  shortcut; the decision makes it the primary deploy path, so the doc follows the decision.

## Project Fingerprint

- Compose: `docker-compose.prod.yml` (production pair + the optional `proxy` profile);
  `docker-compose.yml` is the compose-e2e rig and builds `runtime-dev` for every service.
- Deploy: `scripts/release.sh` (plays) → `infra/roles/kinhive` → `release-state.sh plan` writes
  `.env` and `deploy-state.json`; `scripts/deploy-gate.sh` verifies a running host;
  `scripts/hot-patch.sh` deploys outside the playbook.
- Build identity: `packages/backend/src/build_info.rs` reads `option_env!("KINHIVE_BUILD_SHA")`;
  the Dockerfile passes it as `ARG` + `ENV` before the real `cargo build`.
- Migrations: `packages/backend/src/store/ticket_store.rs` resolves
  `env!("CARGO_MANIFEST_DIR")/src/sql/migrations` at runtime — a compile-time absolute path.
- Tests: `packages/web/src/deployment-topology.test.mts` reads the compose files and Dockerfiles;
  `scripts/tests/*.test.sh` run under `pnpm test:scripts` inside `test:ci`;
  `scripts/smoke-prod-images.sh` boots the production pair (`pnpm test:prod-images`, not in CI).

## Relevant Codebase Surface

| Concept               | Location                                                           | Current behavior                                                                                                         |
| --------------------- | ------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------ |
| Backend service flags | `docker-compose.prod.yml` `services.backend`                       | `user: 65532`, `no-new-privileges`, `cap_drop: ALL`, `pids_limit: 256`, writable rootfs                                  |
| Web service flags     | `docker-compose.prod.yml` `services.web`                           | same set, distroless entrypoint, absolute-path healthcheck                                                               |
| Hot-patch             | `scripts/hot-patch.sh`                                             | builds locally, `docker cp` binary + migrations (backend) and `src`/`public` (web), `docker restart`                     |
| Deploy gate           | `scripts/deploy-gate.sh`                                           | `images` requires `repo@sha256:…` and compares `RepoDigests`; `binary` compares the running file with the recorded image |
| Release record        | `scripts/release-state.sh`, `infra/roles/kinhive/templates/env.j2` | `.env` holds the resolved digests, `deploy-state.json` the same pair plus tag/timestamps                                 |
| Smoke                 | `scripts/smoke-prod-images.sh`                                     | builds both `runtime` stages, boots on an empty volume, asserts entrypoint/command/health/API                            |
| Spec                  | `specs/deployment-security.md` § Container Surface                 | CONTAINER-001 (uid) and CONTAINER-002 (image stages + surface flags)                                                     |

## Domain Concepts

### Reuse

- The release digest already recorded on each host (`deploy-state.json`, `.env`) as the base image.
- The compose healthchecks and the deploy gate as the post-deploy proof.
- `release-state.sh`'s record parsing shape, so the gate, the plan and the hot-patch agree on
  "what this host records".
- The smoke harness from #513 instead of a new bootstrap path.

### Extend

- `docker-compose.prod.yml`: `read_only: true` + a capped `/tmp` tmpfs on both application services.
- `scripts/deploy-gate.sh`: the recorded reference may be `sha256:<image id>`.
- `scripts/smoke-prod-images.sh`: assert the runtime property (flag, refused `docker cp`, writable
  `/tmp`), not only the boot.
- `scripts/hot-patch.sh`: local build + ship stays; the host side becomes an image build.

### Introduce

- **`scripts/hot-patch-remote.sh`** — the host side, streamed over ssh stdin: resolve the recorded
  base, build one image per service, record the image IDs in `.env`, recreate, wait for health,
  probe, gate. It is a separate file so `--local <dir>` can exercise it without a host.
- **`--local <dir>`** — run the same host side against a deployment directory on this machine; the
  loop is then testable in one command and without ssh.
- **`CONTAINER-003`** — the invariant: read-only rootfs + tmpfs, no deploy writes into a container.

## Design

```mermaid
flowchart LR
    subgraph build["operator machine"]
        cargo["cargo build (musl, KINHIVE_BUILD_SHA)"] --> stage["stage: bin + migrations + web tree"]
        vite["pnpm build:web"] --> stage
    end
    subgraph host["host"]
        stage -->|scp / tar| tmp["/tmp/kinhive-hotpatch"]
        record[".env / deploy-state.json"] -->|recorded release digest| dockerfile["thin Dockerfile per service"]
        tmp --> dockerfile
        dockerfile -->|docker build| image["kinhive-*-backend/web:hotpatch-&lt;sha&gt;"]
        image -->|image id| env[".env: KINHIVE_*_IMAGE=sha256:…"]
        env --> up["docker compose up -d"]
        up --> health["healthchecks + /api/nodeInfo"]
        health --> gate["deploy-gate.sh (images accepts the id)"]
    end
```

**Base selection.** `deploy-state.json current.<service>_image` first, then a digest in `.env`;
the value must be `repo@sha256:…` **and present on the host** (`docker image inspect`). A host whose
only record is `sha256:<id>` (i.e. its last deploy was a hot-patch) is refused: rebasing on a
hot-patch image would stack layers and silently change the base. Never `:latest`.

**Migrations.** The locally built binary embeds the build machine's `CARGO_MANIFEST_DIR`, so the
image copies the migrations to exactly that path. The release image keeps its own copy under
`/app/packages/backend`; both are inert for the other build.

**Build stamp.** `option_env!` is not part of cargo's fingerprint, so an already built binary keeps
reporting `dev` after the variable is set. The script checks that the binary contains the SHA and
forces a rebuild of `build_info.rs` when it does not, then fails if the stamp is still absent.

**Record.** The `.env` keys are rewritten in place (appended when missing). `.env` is the host's
record and the gate prefers it; `deploy-state.json` stays the release record, so
`scripts/release.sh status` keeps describing the last released deploy and a rollback still returns
to it. A later full deploy re-renders `.env` from the template.

**Gate.** `images` accepts `sha256:<image id>` and compares it with the container's `.Image`
(a locally built image has no `RepoDigests`); `binary` accepts the same reference for its
`docker create` comparison, which makes the running file equal to the recorded image instead of
reporting a warn.

**Read-only.** `read_only: true` and `tmpfs: ["/tmp:size=64m,mode=1777"]` on `backend` and `web`.
The data volume, the share mounts and the network/ports are unchanged; `proxy` (third-party, host
network, writes its own state) and the dev/e2e rig stay writable.

## Risks and Mitigations

| Risk                                                         | Mitigation                                                                                            |
| ------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------- |
| A base reference that is a tag or a previous hot-patch image | Base must be `@sha256:` from the record and present locally; otherwise the script refuses             |
| Cargo reuses a binary built without the stamp                | Stamp check on the binary + forced rebuild of `build_info.rs`                                         |
| The locally built binary cannot find migrations              | Copy them to the compiled `CARGO_MANIFEST_DIR` path inside the image                                  |
| Compose cannot run an image reference that is an ID          | Measured: `image: sha256:<id>` starts the container (no pull attempted)                               |
| `.env` disagrees with the Ansible template                   | The template re-renders `.env` on the next full deploy; documented in § Fast iteration                |
| A failed recreate leaves the stack on the new image          | Healthchecks, `/api/nodeInfo` probe and the gate all run before the script reports success            |
| Old hot-patch images accumulate on hosts                     | Previous `hotpatch-*` tags are removed after a successful deploy, never forcibly                      |
| Read-only breaks a runtime path not covered by a volume      | The smoke boots the pair on an empty volume under the flag; the live Verify card repeats it on a host |

## Out of Scope

- The `proxy` service; seccomp, AppArmor, `userns-remap`; the dev/test image flavor.

## Test Plan

- `packages/web/src/deployment-topology.test.mts`: both services carry `read_only` + the tmpfs
  entry, `proxy` and the dev rig do not, and hot-patch contains no `docker cp`/`docker restart`,
  builds an image and passes `KINHIVE_BUILD_SHA`.
- `scripts/smoke-prod-images.sh`: boots the production pair on an empty volume with the flag, both
  `ReadonlyRootfs` values are `true`, `docker cp` into either container is refused, `/tmp` is
  writable, healthchecks and `/api/nodeInfo`/`/` unchanged.
- `scripts/hot-patch.sh --local <dir>` against a real local stack: the loop builds both images,
  records the IDs, recreates, waits, and the gate passes on `sha256:`.
- Repo gates: `cargo fmt --all --check`, clippy `--tests -D warnings`, `pnpm test:backend`,
  `pnpm test:ci`.
