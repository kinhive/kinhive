# Analysis: Production Compose Stack and Deployment Guide

## Business Input

Source: authoritative design brief supplied by the user for the change "production compose stack + deployment guide" (free text; authoritative for names and behavior), correcting an earlier brief that assumed no image publishing existed. Consolidated:

- **Goal** — a production compose file runs the CI-published GHCR images on a 1 GB mikr.us VPS, and a deployment doc ties the VPS topology to that stack; deployment is `docker compose pull && docker compose up -d` with no Rust build on the target.
- **In-scope items** — `docker-compose.prod.yml`, `docs/10-deployment.md` (deliverable; already present in the working tree, content contract below), a one-line mention in `docs/README.md`'s "What belongs here" (exact contracts under "Strategic Approach").
- **Out-of-scope items** — any change to `.github/workflows/ci.yml` or its Docker Image Publish job; manual `workflow_dispatch` re-publish of images (future item); TLS termination automation; image signing/SBOM; multi-arch (amd64 only); auto-deploy from CI to the VPS.
- **Constraints** — the target VPS has 1 GB RAM and a from-scratch Rust release build needs > ~2.5 GiB, so images must never be built on the target; Story 63 provides `IROH_BIND_PORT`; Story 64 (persistent node identity, `secret.key`) makes the `/data` volume the identity backup target.

## Linked Work Items

- No GitHub issue — GGQPA-XXX placeholder.
- Story 65 — `requirements/[User-story-65]ghcr-image-publishing-and-prod-compose.md` (this change).
- Story 63 — IROH_BIND_PORT env var (dependency; integration test `packages/backend/tests/iroh_bind_port.rs`, spec `specs/endpoint-runtime.md` § "UDP Bind Port Pinning").
- Story 64 — persistent node identity (dependency for the backup guidance; `secret.key`).

## Project Fingerprint

- pnpm/turbo monorepo; Rust backend (`packages/backend`, axum + Iroh/SQLite/Cedar) and TypeScript web (`packages/web`, Ripple/TSRX; Node pinned in `.nvmrc` = 24).
- Entry points: `backend-rs` binary (API + Iroh P2P), `node --experimental-transform-types src/server.mts` (web UI + `/api` proxy), `health-probe` binary (container healthcheck).
- Testing: cargo-nextest (backend, `packages/backend/tests/`), vitest (web), Playwright (`test:e2e:compose` runs against the `docker-compose.yml` test rig).
- CI: `.github/workflows/ci.yml` (quality/unit, integration/e2e, docker build + compose e2e, and the Docker Image Publish job) and `dependabot-*` workflows.
- Persistence/integration surfaces: SQLite + Iroh data under `IROH_DATA_DIR` (`/data/iroh` in the images); QUIC/UDP P2P transport (Iroh).

## Relevant Codebase Surface

- `.github/workflows/ci.yml` — the `docker-image-publish` job ("Docker Image Publish", lines 300–369) is the image source: `if: github.event_name == 'push'`, `needs: [integration-and-e2e, docker-build-and-compose-e2e]`, `permissions: contents: read, packages: write`, `docker/login-action` to `ghcr.io` with `GITHUB_TOKEN`, `docker/metadata-action` tags `type=ref,event=branch`, `type=sha,prefix=sha-`, `type=raw,value=latest,enable=${{ github.ref == 'refs/heads/master' }}`, pushes `ghcr.io/${{ github.repository }}-backend` and `-web` from the images built in `docker-build-and-compose-e2e`. Green on the latest `master` run. This change leaves it untouched.
- `packages/backend/Dockerfile` — multi-stage `rust:slim` → `gcr.io/distroless/cc-debian12`; ships `backend-rs` + `health-probe`, `VOLUME ["/data/iroh"]`, `ENV IROH_DATA_DIR=/data/iroh`, `EXPOSE 46815`.
- `packages/web/Dockerfile` — `node:${NODE_VERSION}-slim` (build-arg, default 24); runtime `CMD node --experimental-transform-types src/server.mts`, `ENV WEB_PORT=3000`.
- `packages/web/src/server.mts` — serves the UI and proxies `/api` to `BACKEND_STATS_HOST:BACKEND_STATS_PORT` (proxy behavior covered by `server.test.mts`).
- `docker-compose.yml` — explicitly a 2-peer P2P test rig: peer-1/peer-2 backends + webs, `kinhive-network` bridge, host ports 13000/13002 and 13815/13817, `/shared` + `/sync` bind mounts, `health-probe` and node-fetch healthchecks — the source for the prod compose's env names, healthchecks, and commented shared-dir mount examples.
- `specs/endpoint-runtime.md` § "UDP Bind Port Pinning" + `packages/backend/tests/iroh_bind_port.rs` — Story 63's `IROH_BIND_PORT` contract and its integration test; the prod compose pins this env var to the host's forwarded UDP port.
- `docs/10-deployment.md` — this change's deployment-runbook deliverable (present in the working tree); content contract under "Strategic Approach".
- `docs/README.md` — index of the numbered guides; "What belongs here" gains the one-line deployment/operations mention.
- `docs/` — numbered guides 05, 06, 07, 09 exist; `10-deployment.md` slots in next.
- `.nvmrc` — pins Node 24; already consumed by the Docker Image Publish job's web image build.

## Domain Concepts

### Reuse

- **The two Dockerfiles and the published GHCR images as-is** — `ghcr.io/baterja/kinhive-backend:latest` and `ghcr.io/baterja/kinhive-web:latest` are produced by the existing `ci.yml` Docker Image Publish job; production only pulls them.
- **Healthcheck semantics** — `/usr/local/bin/health-probe` (backend) and node fetch (web), same contracts as `docker-compose.yml`.
- **Env-var configuration** — `IROH_DATA_DIR`, `IROH_BIND_PORT`, `BACKEND_STATS_PORT`, `BACKEND_STATS_HOST`, `WEB_PORT`, `RUST_LOG` are already read by the binaries.
- **The Docker Image Publish job in `ci.yml`** — stays exactly as-is; it is the image source named by the deployment doc.

### Extend

- **Deployment knowledge** — from absent to a first-class runbook (`docs/10-deployment.md`) plus a one-line index mention in `docs/README.md`'s "What belongs here".

### Introduce

- **`docker-compose.prod.yml`** — the existing compose file is a test rig by its own header comment and layout; production needs a single-peer, host-networked stack pulling registry images.
- **`network_mode: host` services** — new for this repo (the test rig uses a bridge network); justified by Iroh QUIC/UDP + IPv6 reachability.

### Business Rules

- Images must never be built on the target VPS (from-scratch Rust release build > ~2.5 GiB RAM vs 1 GB VPS) — CI builds and publishes them; production only pulls.
- The Iroh QUIC/UDP endpoint must see raw UDP and the host's IPv6 address for direct peer connections — Docker NAT breaks both, hence `network_mode: host` for both services.
- GHCR packages are private by default — every consuming host must `docker login ghcr.io` (PAT `read:packages`) or the packages must be made public.
- The `/data` volume holds the node identity (Story 64's `secret.key`) — backing it up is backing up identity.
- Port mapping on mikr.us: per-user `10000+ID`=SSH, `20000+ID` and `30000+ID` forward TCP+UDP (extra 5 panel ports are TCP-only); shared public IPv4 + own IPv6. Exactly one UDP-capable port maps to `IROH_BIND_PORT`, one TCP port to `WEB_PORT`.

## Strategic Approach

### Candidates

1. **Host-network prod compose + deployment runbook around the existing CI publishing (recommended).** New `docker-compose.prod.yml` running `ghcr.io/baterja/kinhive-backend:latest` and `ghcr.io/baterja/kinhive-web:latest` with `restart: unless-stopped` and `network_mode: host`; `docs/10-deployment.md` (deliverable) documenting the mikr.us topology, port mapping, registry auth, pull/up, and backups; one-line mention in `docs/README.md`. The `ci.yml` Docker Image Publish job is the image source and stays as-is — no workflow work. Effort: S.
2. **Build images on the VPS (`docker compose up --build`).** Rejected: a from-scratch Rust release build needs > ~2.5 GiB RAM; the VPS has 1 GB — the build OOMs. Pulling the already-published images is the whole point.
3. **CI auto-deploys to the VPS over SSH after publishing.** Rejected: explicitly out of scope; couples CI to production credentials and adds failure modes; `docker compose pull && docker compose up -d` is the intended update path.

### Recommendation

Candidate 1.

### Rationale

Minimal additive change: image publishing already works and is green on `master`, so the only real gap is production topology and documentation. The production compose file is decoupled from the test rig; the runbook captures the port/registry/backup knowledge that currently has no home in the repo. Nothing existing changes behavior.

## Risks & Gaps

### Technical Risks

- **`network_mode: host` drops container network isolation** — mitigation: accepted (single-purpose VPS; panel-level port forwarding is the exposure boundary).
- **UDP port must be pinned** — without `IROH_BIND_PORT` (Story 63) the QUIC endpoint picks an ephemeral port that cannot be forwarded. Mitigation: hard dependency on Story 63 (`specs/endpoint-runtime.md` § "UDP Bind Port Pinning"); compose sets `IROH_BIND_PORT` to the host's forwarded UDP port.
- **Private GHCR packages break anonymous pulls** — mitigation: `docs/10-deployment.md` documents the PAT (`read:packages`) login and the make-public alternative.

### Product Risks

- **Accidental divergence between test rig and prod compose** (env names, healthcheck commands) — mitigation: keep env names identical to `docker-compose.yml` and cite it in the prod file's comments.

### Knowledge Gaps

- Exact mikr.us port allocation choice (which of `20000+ID` / `30000+ID` feeds `IROH_BIND_PORT` vs `WEB_PORT`) is operator preference; the runbook presents the mapping rule, not a mandated port.
- GHCR retention/pruning policy for `sha-*` tags is undefined for the existing Docker Image Publish job — see Open Question 2.

### Open Questions

1. **[RESOLVED]** The image-source discrepancy: an earlier brief stated that no image-publishing workflow exists, while the working tree's `ci.yml` contains a `docker-image-publish` job. Discovery confirms the job is working and green on the latest `master` run. Resolution: `ci.yml`'s existing Docker Image Publish job stays as-is and is the image source for production; no new workflow is added by this change.
2. **[DEFERRED]** GHCR retention/pruning policy for `sha-*` tags — accepted as UNMITIGATED for now (image sprawl risk, a property of the existing job).

## Ready-for-Canvas Checklist

- [x] Goal unambiguous
- [x] In/out of scope defined
- [x] Concepts mapped to code
- [x] Approach chosen
- [x] Open questions resolved or explicitly deferred
