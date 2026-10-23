# User Story 65: Ship a Production Compose Stack and Deployment Guide

## Status

- State: Implemented
- Readiness: Implemented and verified locally — `docker-compose.prod.yml` (host networking, `backend-data` volume, `IROH_BIND_PORT`) + `docs/10-deployment.md` (mikr.us 2-host runbook) + `docs/README.md` mention; Python YAML parse green. Live gate: booting the stack on the VPS against the images the existing `ci.yml` Docker Image Publish job publishes.
- Related: Story 63 (IROH_BIND_PORT), Story 64 (persistent node identity)

## Story

As an operator deploying Kinhive on a 1 GB VPS,
I want a production compose file that runs the CI-published GHCR images on the host and a deployment guide that ties the VPS topology to that stack,
so that I can deploy and update with `docker compose pull && docker compose up -d` without ever compiling Rust on the target machine.

## Problem

Container images are ALREADY published to GHCR on every push — the gap is only the production topology and the documentation:

- `.github/workflows/ci.yml` has a working `docker-image-publish` job ("Docker Image Publish", lines 300–369): gated on `if: github.event_name == 'push'`, `needs: [integration-and-e2e, docker-build-and-compose-e2e]`, logs in via `docker/login-action` to `ghcr.io` with `GITHUB_TOKEN` (`permissions: packages: write`), tags with `docker/metadata-action` (`type=ref,event=branch`, `type=sha,prefix=sha-`, `type=raw,value=latest,enable=${{ github.ref == 'refs/heads/master' }}`) and pushes `ghcr.io/${{ github.repository }}-backend` and `-web` from the images built in `docker-build-and-compose-e2e`. It is green on the latest `master` run. It stays as-is and is the image source for production.
- What is missing is how to RUN those images in production: the only compose file, `docker-compose.yml`, is explicitly a 2-peer P2P test rig (peer-1/peer-2 services, host ports 13000/13002 and 13815/13817, e2e shared-dir bind mounts) — not a production stack.
- There is no production topology documentation: no runbook mapping the mikr.us VPS port scheme to the services, no registry-auth guidance, no backup guidance for the node identity (Story 64's `secret.key`).
- A from-scratch Rust release build needs more than ~2.5 GiB RAM. The target VPS has 1 GB, so images must never be built on the target — production must consume the images CI already publishes.

## Desired Outcome

1. `docker-compose.prod.yml` at the repo root — two services pulling the published images `ghcr.io/baterja/kinhive-backend:latest` and `ghcr.io/baterja/kinhive-web:latest`, each with `restart: unless-stopped` and `network_mode: host` (rationale: the backend runs an Iroh QUIC/UDP P2P endpoint that must see raw UDP and the host's IPv6 address for direct peer connections — Docker NAT breaks both; the VPS is single-purpose, so the lost container isolation is accepted):
   - backend: env `IROH_DATA_DIR=/data/iroh`, `IROH_BIND_PORT` (Story 63's env var — pin the QUIC/UDP port to the host's forwarded UDP port), `BACKEND_STATS_PORT=46815`, `RUST_LOG=info`; named volume `backend-data:/data`; commented example bind mounts for shared-file dirs (the e2e compose mounts `/shared` and `/sync` — see `docker-compose.yml`); healthcheck `/usr/local/bin/health-probe`.
   - web: env `WEB_PORT=3000`, `BACKEND_STATS_HOST=127.0.0.1`, `BACKEND_STATS_PORT=46815`; healthcheck via node fetch.
2. `docs/10-deployment.md` (docs numbering: 05, 06, 07, 09 exist) — the deployment runbook, delivered as part of this change (present in the working tree; its content contract is): the 2-host mikr.us VPS setup (per-user ports `10000+ID`=SSH, `20000+ID` + `30000+ID` forward TCP+UDP, extra 5 panel ports TCP-only, shared public IPv4 + own IPv6); map one UDP-capable port to `IROH_BIND_PORT` and one TCP port to `WEB_PORT`; name the existing `ci.yml` Docker Image Publish job as the GHCR image source (never build on the VPS); `docker login ghcr.io` with a PAT `read:packages` OR make the packages public (GHCR packages are private by default — document both); `docker compose pull && docker compose up -d`; `/data` volume backups = node identity (Story 64's `secret.key`).
3. A one-line mention in `docs/README.md`'s "What belongs here" pointing at the deployment and operations guide (`10-deployment.md`).

## Migration Plan

1. Add `docker-compose.prod.yml` (Goal 1); depends on Story 63 providing `IROH_BIND_PORT` (implemented as the `packages/backend/tests/iroh_bind_port.rs` integration test and `specs/endpoint-runtime.md` § "UDP Bind Port Pinning").
2. Deliver `docs/10-deployment.md` (Goal 2) against the content contract in Desired Outcome 2; its image-source statement must name the existing `ci.yml` Docker Image Publish job.
3. Add the one-line mention to `docs/README.md`'s "What belongs here" (Goal 3).
4. No GitHub Actions workflow is added or modified — `ci.yml`'s Docker Image Publish job stays exactly as it is and remains the image source. The change touches only the two doc files and the new compose file.

## Verification

- In-repo gate: `docker-compose.prod.yml` parses (`python3 -c "import yaml, yaml.safe_load(open(...))"`), `docker compose config` sanity where docker exists. NOTE: the current build container has NO docker daemon — YAML validation is the local gate; live verification is booting the stack on the VPS against the images the Docker Image Publish job already pushes on every `master` push.
- Manual verification on the VPS: `docker compose pull && docker compose up -d`; both healthchecks green; web reachable on the mapped TCP port; backend reachable through the web's `/api` proxy and accepting QUIC on `IROH_BIND_PORT`.
- Doc verification: every runbook step in `docs/10-deployment.md` is executable as written against the mikr.us port scheme; `docs/README.md` lists the deployment guide under "What belongs here".

## Risks

- **`network_mode: host` removes container network isolation** — accepted: single-purpose VPS; exposure is bounded by the mikr.us panel port forwarding.
- **GHCR packages are private by default** — `docker compose pull` fails without `docker login ghcr.io`; mitigated by documenting both the PAT (`read:packages`) login and making the packages public.
- **`IROH_BIND_PORT` depends on Story 63** — until it lands, the backend binds an ephemeral UDP port that cannot be forwarded; the prod compose file is written against Story 63's env var (`specs/endpoint-runtime.md` § "UDP Bind Port Pinning"). UNMITIGATED until Story 63 lands (dependency recorded).
- **Image sprawl in GHCR** — the Docker Image Publish job adds `sha-` tags on every push and there is no retention policy. UNMITIGATED (accepted for now; a property of the existing job, out of this change's scope).
- **Drift between the test rig and the prod compose** (env names, healthcheck commands) — mitigation: keep env names identical to `docker-compose.yml` and cite it in the prod file's comments.

## Out of Scope

- Manual `workflow_dispatch` re-publish of images (the Docker Image Publish job runs on push only) — future item.
- Any change to `.github/workflows/ci.yml` or its Docker Image Publish job.
- TLS termination automation (mikr.us free subdomains already terminate HTTPS; Cloudflare Tunnel is an alternative).
- Image signing / SBOM generation.
- Multi-arch images (amd64 only).
- Auto-deploy from CI to the VPS.

## Acceptance Criteria

- [x] Given `docker-compose.prod.yml`, When inspected, Then it defines exactly two services pulling `ghcr.io/baterja/kinhive-backend:latest` and `ghcr.io/baterja/kinhive-web:latest`, each with `restart: unless-stopped` and `network_mode: host`. (Image names parameterized as `ghcr.io/${GITHUB_REPOSITORY_OWNER:-baterja}/…` — defaults to `baterja`; verified via Python YAML parse.)
- [x] Given the backend service, When inspected, Then it sets `IROH_DATA_DIR=/data/iroh`, `IROH_BIND_PORT`, `BACKEND_STATS_PORT=46815`, `RUST_LOG=info`, mounts the named volume `backend-data:/data`, and healthchecks via `/usr/local/bin/health-probe`. (Verified via Python YAML parse.)
- [x] Given the web service, When inspected, Then it sets `WEB_PORT=3000`, `BACKEND_STATS_HOST=127.0.0.1`, `BACKEND_STATS_PORT=46815`, and healthchecks via a node fetch.
- [x] Given the compose file, When inspected, Then commented example bind mounts for shared-file dirs exist, mirroring the `/shared` and `/sync` mounts in `docker-compose.yml`.
- [x] Given `docs/10-deployment.md`, When read, Then it covers the 2-host mikr.us VPS layout (ports `10000+ID`=SSH, `20000+ID` and `30000+ID` forward TCP+UDP, extra 5 panel ports TCP-only, shared public IPv4 + own IPv6), maps one UDP-capable port to `IROH_BIND_PORT` and one TCP port to `WEB_PORT`, names the existing `ci.yml` Docker Image Publish job as the GHCR image source, documents `docker login ghcr.io` with a PAT `read:packages` and the make-packages-public alternative (GHCR packages are private by default), `docker compose pull && docker compose up -d`, and `/data` volume backups as node-identity backups (Story 64's `secret.key`).
- [x] Given `docs/README.md`, When read, Then "What belongs here" contains a one-line mention of the deployment and operations guide (`10-deployment.md`).
- [x] Given no docker daemon locally, When the change is verified in-repo, Then `docker-compose.prod.yml` passes Python YAML parsing and the documented live gate is booting the stack on the VPS against the images CI already publishes.
