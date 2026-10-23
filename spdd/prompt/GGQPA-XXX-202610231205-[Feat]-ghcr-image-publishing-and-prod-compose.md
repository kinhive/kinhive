# REASONS Canvas: Production Compose Stack and Deployment Guide

## Linked Work Items

- No GitHub issue — GGQPA-XXX placeholder.
- Story 65 — `requirements/[User-story-65]ghcr-image-publishing-and-prod-compose.md` (primary).
- Story 63 (IROH_BIND_PORT) — dependency: provides the `IROH_BIND_PORT` env var the prod compose pins to the host's forwarded UDP port (integration test `packages/backend/tests/iroh_bind_port.rs`, spec `specs/endpoint-runtime.md` § "UDP Bind Port Pinning").
- Story 64 (persistent node identity) — dependency: `/data` volume backups are node-identity backups (`secret.key`).
- Analysis: `spdd/analysis/GGQPA-XXX-202610231205-[Analysis]-ghcr-image-publishing-and-prod-compose.md`.

## R — Requirements

### Goal

A production compose stack runs the CI-published GHCR images on a 1 GB VPS and a deployment guide covers the mikr.us topology, so deployment is `docker compose pull && docker compose up -d` with no Rust build on the target.

### In Scope

- `docker-compose.prod.yml` at the repo root: two services pulling `ghcr.io/baterja/kinhive-backend:latest` and `ghcr.io/baterja/kinhive-web:latest` (published by the existing `ci.yml` Docker Image Publish job), `restart: unless-stopped`, `network_mode: host` for both (Iroh QUIC/UDP must see raw UDP and the host's IPv6 address — Docker NAT breaks both; single-purpose VPS, isolation loss accepted). Backend env `IROH_DATA_DIR=/data/iroh`, `IROH_BIND_PORT` (Story 63), `BACKEND_STATS_PORT=46815`, `RUST_LOG=info`; named volume `backend-data:/data`; commented example bind mounts for shared-file dirs (cf. `/shared` + `/sync` in `docker-compose.yml`); healthcheck `/usr/local/bin/health-probe`. Web env `WEB_PORT=3000`, `BACKEND_STATS_HOST=127.0.0.1`, `BACKEND_STATS_PORT=46815`; healthcheck via node fetch.
- `docs/10-deployment.md` (docs numbering: 05, 06, 07, 09 exist) — the deployment runbook, delivered as part of this change (present in the working tree; content contract): 2-host mikr.us VPS setup (per-user ports `10000+ID`=SSH, `20000+ID` + `30000+ID` forward TCP+UDP, extra 5 panel ports TCP-only, shared public IPv4 + own IPv6); map one UDP-capable port to `IROH_BIND_PORT` and one TCP port to `WEB_PORT`; name the existing `ci.yml` Docker Image Publish job as the GHCR image source; `docker login ghcr.io` with PAT `read:packages` OR make packages public (private by default); `docker compose pull && docker compose up -d`; `/data` volume backups = node identity (Story 64's `secret.key`).
- One-line mention in `docs/README.md`'s "What belongs here" pointing at `10-deployment.md` (deployment and operations guides).

### Out of Scope

- Manual `workflow_dispatch` re-publish of images (the Docker Image Publish job runs on push only) — future item.
- Any change to `.github/workflows/ci.yml` or its Docker Image Publish job.
- TLS termination automation (mikr.us free subdomains already terminate HTTPS; Cloudflare Tunnel is an alternative).
- Image signing / SBOM generation.
- Multi-arch images (amd64 only).
- Auto-deploy from CI to the VPS.

### Acceptance Criteria

- [ ] Given `docker-compose.prod.yml`, When inspected, Then it defines exactly two services pulling `ghcr.io/baterja/kinhive-backend:latest` and `ghcr.io/baterja/kinhive-web:latest`, each with `restart: unless-stopped` and `network_mode: host`.
- [ ] Given the backend service, When inspected, Then env `IROH_DATA_DIR=/data/iroh`, `IROH_BIND_PORT`, `BACKEND_STATS_PORT=46815`, `RUST_LOG=info`, volume `backend-data:/data`, commented example shared-dir bind mounts, and healthcheck `/usr/local/bin/health-probe` are all set.
- [ ] Given the web service, When inspected, Then env `WEB_PORT=3000`, `BACKEND_STATS_HOST=127.0.0.1`, `BACKEND_STATS_PORT=46815` and a node-fetch healthcheck are set.
- [ ] Given `docs/10-deployment.md`, When read, Then it covers the mikr.us port scheme (`10000+ID`=SSH, `20000+ID` and `30000+ID` TCP+UDP, extra 5 panel ports TCP-only, shared public IPv4 + own IPv6), the `IROH_BIND_PORT`→UDP-port and `WEB_PORT`→TCP-port mapping, the existing `ci.yml` Docker Image Publish job as the GHCR image source, `docker login ghcr.io` with a PAT `read:packages` and the make-public alternative, `docker compose pull && docker compose up -d`, and `/data` backups as node-identity backups (Story 64's `secret.key`).
- [ ] Given `docs/README.md`, When read, Then "What belongs here" contains a one-line mention of the deployment and operations guide (`10-deployment.md`).
- [ ] Given no docker daemon locally, When the change is checked in-repo, Then `docker-compose.prod.yml` passes Python YAML parsing and the live gate is booting the stack on the VPS against the images CI already publishes.

### Non-functional Requirements

- Performance: no build on the target host — it just pulls (1 GB RAM suffices; never builds Rust); publishing already happens CI-side in the Docker Image Publish job.
- Security: GHCR packages private by default — document PAT `read:packages` login and the make-public alternative; `network_mode: host` accepted on a single-purpose VPS with panel port forwarding as the exposure boundary.
- Observability: container healthchecks gate readiness; `RUST_LOG=info` for backend logs; image provenance visible in the existing CI job's run logs.

## E — Entities

```mermaid
classDiagram
    class PublishedImage {
      +string repository
      +string tag_latest
      +string tag_sha
    }
    class ExistingImagePublishJob {
      +string location
      +string trigger
    }
    class ProdStack {
      +string network_mode
      +string restart_policy
    }
    class BackendService {
      +string IROH_DATA_DIR
      +string IROH_BIND_PORT
      +int BACKEND_STATS_PORT
      +string RUST_LOG
    }
    class WebService {
      +int WEB_PORT
      +string BACKEND_STATS_HOST
      +int BACKEND_STATS_PORT
    }
    class NamedVolume {
      +string name
      +string mount
    }
    ExistingImagePublishJob "1" --> "2" PublishedImage : builds and pushes (existing, unchanged)
    ProdStack "1" *-- "1" BackendService
    ProdStack "1" *-- "1" WebService
    BackendService "1" --> "1" NamedVolume : mounts
    BackendService ..> PublishedImage : ...-backend:latest
    WebService ..> PublishedImage : ...-web:latest
```

- **PublishedImage** — `ghcr.io/baterja/kinhive-backend` and `ghcr.io/baterja/kinhive-web`; tags `latest` + `sha-<short sha>`. Invariant: every `sha-` tag corresponds to exactly one source commit; `latest` tracks `master`. Read-only reference for this change — produced by the existing publish job.
- **ExistingImagePublishJob** — the `docker-image-publish` job ("Docker Image Publish", lines 300–369) in `.github/workflows/ci.yml`: `if: github.event_name == 'push'`, `needs: [integration-and-e2e, docker-build-and-compose-e2e]`, `docker/login-action` (ghcr.io, `GITHUB_TOKEN`, `permissions: packages: write`), `docker/metadata-action` tags `type=ref,event=branch`, `type=sha,prefix=sha-`, `type=raw,value=latest,enable=${{ github.ref == 'refs/heads/master' }}`. Read-only reference — untouched by this change.
- **ProdStack / BackendService / WebService** — service definitions in `docker-compose.prod.yml`; both host-networked with `restart: unless-stopped`. Invariant: web reaches backend at `127.0.0.1:46815` (host networking makes loopback valid).
- **NamedVolume** — `backend-data:/data`; holds SQLite DB + Iroh data. Invariants: survives `docker compose down` (only `down -v` removes it); it is the backup target (node identity, Story 64's `secret.key`).

## A — Approach

### Chosen Strategy

Additive infrastructure-and-docs change: (1) a production compose file that pulls the `:latest` images the `ci.yml` Docker Image Publish job already pushes (`ghcr.io/baterja/kinhive-backend` / `-web`) and runs both services with `network_mode: host` (raw UDP + host IPv6 for Iroh QUIC; web → backend over loopback, `BACKEND_STATS_HOST=127.0.0.1`); (2) `docs/10-deployment.md` (deliverable; present in the working tree) documenting the 2-host mikr.us setup, the port mapping (`IROH_BIND_PORT`→UDP, `WEB_PORT`→TCP), registry auth, pull/up, and `/data` backups; (3) a one-line index mention in `docs/README.md`. No application code changes and no workflow changes — the existing Docker Image Publish job stays as-is and is the image source.

### Rejected Alternatives

- **Add a dedicated image-publishing workflow** — rejected: the `ci.yml` Docker Image Publish job already builds, tags and pushes both images on every push and is green on the latest `master` run; duplicating it would create two competing tag sources (analysis Open Question 1, RESOLVED).
- **Build images on the VPS (`docker compose up --build`)** — rejected: from-scratch Rust release build needs > ~2.5 GiB RAM vs 1 GB VPS; it OOMs.
- **CI auto-deploy over SSH to the VPS** — rejected: explicitly out of scope; couples CI to production credentials; `docker compose pull && up -d` is the update path.
- **Bridge network + published ports in prod** — rejected: Docker NAT breaks Iroh's direct QUIC connections (no raw UDP visibility, no host IPv6 address).
- **Reuse `docker-compose.yml` with profiles** — rejected: it is explicitly a 2-peer test rig (peer-1/peer-2, bridge network, e2e bind mounts); folding production in would entangle the e2e harness.

### Migration / Rollout

- New compose file plus doc deliverables; no existing behavior changes. Rollback = revert the commit / stop the stack.
- First rollout: on the VPS: `docker login ghcr.io` (or packages made public) → `docker compose pull && docker compose up -d` → both healthchecks green.
- `latest` + `sha-` tags from the existing publish job allow pinning back to a previous image if a release misbehaves (rollback plan in Safeguards).

## S — Structure

### Module / Package Layout

- repo root — compose files; gains `docker-compose.prod.yml` next to `docker-compose.yml`.
- `docs/` — numbered guides (05, 06, 07, 09); `10-deployment.md` is this change's deliverable (present in the working tree); `docs/README.md` gains the one-line mention.
- `.github/workflows/` — unchanged; `ci.yml`'s Docker Image Publish job remains the image source.

### New Files

- `docker-compose.prod.yml` — production stack (backend + web from GHCR `:latest`).
- `docs/10-deployment.md` — mikr.us VPS deployment runbook (deliverable of this change; already present in the working tree).

### Modified Files

- `docs/README.md` — one-line mention added to "What belongs here" ("Deployment and operations guides (see `10-deployment.md`)").

### External Contracts

- GHCR package refs consumed: `ghcr.io/baterja/kinhive-backend`, `ghcr.io/baterja/kinhive-web`; tags `latest`, `sha-<short sha>` (produced by the existing `ci.yml` Docker Image Publish job — unchanged contract).
- Compose env contract — backend: `IROH_DATA_DIR`, `IROH_BIND_PORT`, `BACKEND_STATS_PORT`, `RUST_LOG`; web: `WEB_PORT`, `BACKEND_STATS_HOST`, `BACKEND_STATS_PORT`.
- No API endpoints, message schemas, or DB tables added/changed.

## O — Operations

Infrastructure artifacts rather than application methods; the operations are the service definitions and the deployment runbook steps. The existing publish job is a read-only reference.

```yaml
# docker-compose.prod.yml
services:
  backend:
    image: ghcr.io/baterja/kinhive-backend:latest # pushed by ci.yml's Docker Image Publish job
    restart: unless-stopped
    network_mode: host
    environment:
      IROH_DATA_DIR: /data/iroh
      IROH_BIND_PORT: "${IROH_BIND_PORT:?set to the host's forwarded UDP port}" # Story 63
      BACKEND_STATS_PORT: "46815"
      RUST_LOG: info
    volumes:
      - backend-data:/data
      # - /srv/kinhive/shared:/shared   # optional; cf. docker-compose.yml (/shared, /sync)
    healthcheck:
      test: ["CMD", "/usr/local/bin/health-probe"]
  web:
    image: ghcr.io/baterja/kinhive-web:latest # pushed by ci.yml's Docker Image Publish job
    restart: unless-stopped
    network_mode: host
    environment:
      WEB_PORT: "3000"
      BACKEND_STATS_HOST: 127.0.0.1
      BACKEND_STATS_PORT: "46815"
    healthcheck:
      test:
        [
          "CMD",
          "node",
          "-e",
          "fetch('http://127.0.0.1:3000/').then(r=>process.exit(r.ok?0:1)).catch(()=>process.exit(1))",
        ]
volumes:
  backend-data:
```

- Preconditions: `docker login ghcr.io` completed (PAT `read:packages` or packages public); `IROH_BIND_PORT` set to the host's forwarded UDP-capable port (Story 63); a TCP port forwarded to `WEB_PORT`.
- Postconditions: both services run host-networked and restart unless stopped; web proxies `/api` to `127.0.0.1:46815`; backend QUIC reachable at the host's forwarded UDP port.
- Side effects: named volume `backend-data` created on first `up`.
- Error modes: missing `IROH_BIND_PORT` fails compose interpolation (`:?` guard) instead of silently binding an ephemeral port; unhealthy containers reported by healthchecks; pull failure on unauthenticated hosts against private packages (documented in `docs/10-deployment.md`).

Read-only reference — existing image publishing (unchanged by this change):

- **`ci.yml` → job `docker-image-publish` ("Docker Image Publish", lines 300–369)** — on every push (`if: github.event_name == 'push'`, after `integration-and-e2e` and `docker-build-and-compose-e2e` pass): `docker/login-action` to `ghcr.io` with `GITHUB_TOKEN` (`permissions: packages: write`), `docker/metadata-action` tags `type=ref,event=branch`, `type=sha,prefix=sha-`, `type=raw,value=latest,enable=${{ github.ref == 'refs/heads/master' }}`, pushes `ghcr.io/${{ github.repository }}-backend` and `-web`. Green on the latest `master` run.

Call sequence (deploy/update, as documented in `docs/10-deployment.md`): `docker login ghcr.io` (once per host, unless packages are public) → `docker compose pull` → `docker compose up -d` → healthchecks (`/usr/local/bin/health-probe`, node fetch) gate readiness. Backups: snapshot the `backend-data` volume's `/data` (node identity, Story 64's `secret.key`).

## N — Norms

- Compose style mirrors `docker-compose.yml`: comment blocks explaining port choices and rationales, env-var overrides where sensible, `health-probe` / node-fetch healthchecks (cite `docker-compose.yml`).
- Docs follow the numbered-guide convention (`docs/05` … `docs/09` → `docs/10-deployment.md`), indexed from `docs/README.md`'s "What belongs here".
- Spec/test cross-references use the repo's real names: `specs/endpoint-runtime.md` § "UDP Bind Port Pinning", `packages/backend/tests/iroh_bind_port.rs`.
- CI conventions (buildx, GHA cache, explicit `permissions` blocks) are honored by leaving `ci.yml` untouched.
- SPDD: full flow (this Canvas); commit trailers `SPDD: full` + `Instructions-Read` when implementing.

## S — Safeguards

### Unit Tests

- N/A — no application code changes.

### Integration / Contract Tests

- YAML validity check for `docker-compose.prod.yml` (`python3 -c "import yaml, sys; yaml.safe_load(open(p))"` or equivalent script/test).
- `docker compose -f docker-compose.prod.yml config` sanity where a docker daemon exists (CI runner or the VPS — not the local build container).
- Existing `pnpm test:e2e:compose` continues to guard the test rig (`docker-compose.yml`) — unchanged.

### Static / Lint Rules

- YAML parse is the local gate — the current build container has NO docker daemon; `docker compose config` runs where docker exists.
- Pre-commit gates: prettier (YAML/Markdown formatting), SPDD hooks.

### Observability

- Image provenance and publish history via the existing `ci.yml` Docker Image Publish job's run logs (no new observability surface).
- Container healthchecks (`/usr/local/bin/health-probe`, node fetch) as the runtime signal; `RUST_LOG=info` for backend logs.

### Rollback Plan

- Revert the commit (removes the compose file and doc changes; nothing existing changes behavior). For a bad deployed image: redeploy pinned to the previous `sha-<short sha>` tag already published by the existing job. The `backend-data` volume is never touched by either rollback.

## Consistency Findings

- **Image-source discrepancy — RESOLVED.** An earlier brief stated no image-publishing workflow exists and planned a standalone one, while the working tree's `ci.yml` already contains a working `docker-image-publish` job. Resolution: `ci.yml`'s existing Docker Image Publish job stays as-is and is the image source for the production stack; no new workflow is added (analysis Open Question 1, RESOLVED). The `docs/10-deployment.md` contract names that job accordingly.
- **Story 63 cross-references — RESOLVED.** Spec/test names now point at what actually exists in the repo: `specs/endpoint-runtime.md` § "UDP Bind Port Pinning" and `packages/backend/tests/iroh_bind_port.rs`.
- Every entity in **E** appears in **O** (the compose definitions; the publish job as an explicit read-only reference) or is a read-only reference (PublishedImage consumed by services).
- Every file in **S (Structure)** appears in **O**: the compose file with a full definition, `docs/10-deployment.md` as the deploy/update call sequence, `docs/README.md` as the one-line index mention.
- Every acceptance criterion in **R** maps to a check in **S (Safeguards)** (YAML parse / `compose config` for the structural ones) or to the explicitly documented live gate (booting the stack on the VPS).
- No contradiction between **A** and **O**: the `:?` interpolation guard in `O` is the operational form of the Story 63 dependency declared in **A**.
