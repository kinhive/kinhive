# User Story 117: Deploy a named image tag and roll back with one command

## Status

State: Defined
Readiness: Ready — compose plus Ansible, no application code. Complements Story 90: that card proves the hosts run a pinned digest, this one makes the tag an input and the previous tag recoverable.
Related: Story 65 (GHCR publishing and the compose stack), Story 90 (image drift and data-volume shadowing), Story 66 (Ansible deployment), `spdd/analysis/burndown-audit-2026-10-31/[Analysis]-dependency-and-upgrade-risk-plan.md`.

## Story

As the operator of a Kinhive deployment, I want to deploy a specific published image tag and roll back to the previous one in one command, so that a bad release is a step backwards instead of an archaeology exercise on `latest`.

## Problem

The production stack runs whatever `latest` pointed at when it was last pulled: `docker-compose.prod.yml:27` and `:51` reference `…-backend:latest` and `…-web:latest`. Caddy in the same file is digest-pinned (`:82`), so the stack is rigorous about a proxy image and casual about the two images that matter.

The pieces for reproducibility exist and are unused: CI publishes `sha-<short>` tags for both images (`ci.yml:397-409`, `docker/metadata-action` with `type=sha,prefix=sha-`). Nothing under `infra/roles` or `infra/playbooks` accepts an image tag — `infra/roles/kinhive/templates/env.j2` carries runtime configuration, not deployment identity — and there is no rollback play, so "the previous version" is not recorded anywhere on the host.

The result: after a bad deploy the operator cannot say which build is running, cannot return to the one that worked, and has no pre-deploy copy of `backend-data` to fall back on if the bad build wrote to the store.

## Design

- `docker-compose.prod.yml` resolves both images from `BACKEND_IMAGE_TAG` and `WEB_IMAGE_TAG`, defaulting to `latest` so a manual `docker compose pull` on a dev box still works.
- The deploy play takes the tag as a variable, records the outgoing tag next to the incoming one on the host, and gates on a pre-deploy backup of the `backend-data` volume.
- A rollback play reads the recorded previous tag, redeploys it, and runs the same post-deploy gates as a normal deploy (`/api/nodeInfo` answers 401, which is the proxy's liveness plus auth wiring in one probe).

## Acceptance Criteria

- [ ] `docker-compose.prod.yml` resolves both application images from an env var with a working default; no `:latest` is hardcoded in the file.
- [ ] The deploy writes the deployed tag and the previous tag to the host, and that record survives a reboot.
- [ ] A rollback play redeploys the previous tag and the post-deploy gates pass afterwards.
- [ ] The deploy aborts when the pre-deploy `backend-data` backup fails, before any container is replaced.
- [ ] A normal deploy of the same tag twice is idempotent.

## Dependencies

- Story 90 — decides where `backend-data` actually lives (the anonymous-volume shadowing); the backup step must target the real path.
