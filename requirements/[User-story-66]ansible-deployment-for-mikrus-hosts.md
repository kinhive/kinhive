# User Story 66: Ansible-Managed Deployment for Self-Hosted VPSes

## Status

- State: Implemented
- Readiness: Implemented and verified live on 2 Ubuntu 24.04 hosts: playbook green + idempotent (changed=0), Docker 29.9.2 via the official apt repo, stack healthy, web + QUIC/UDP ports listening, and a share→invite→redeem e2e proved DIRECT peer connections (iptables INPUT byte counters: 532 MB public IPv6 + 358 MB shared public IPv4 vs 0.36 MB on relays).
- Related: Story 63 (IROH_BIND_PORT), Story 64 (secret.key), Story 65 (docker-compose.prod.yml + deployment guide)

## Story

As an operator deploying Kinhive on mikr.us VPSes,
I want the Story 65 manual runbook automated as a generic Ansible playbook under `infra/` that I run from my operator host via `ansible-playbook`,
so that every host comes up reproducibly from one command and no hostname, SSH port, or key path ever lands in a git repo.

## Problem

- Story 65 (`docs/10-deployment.md`) is a manual runbook: copy `docker-compose.prod.yml`, hand-write `.env` with per-host port arithmetic, `docker login ghcr.io`, `docker compose pull && up -d`. Repeated per host and per update it is error-prone — a mistyped `20000+ID` breaks the forwarded UDP port and peers fall back to relay.
- Docker installation is ad-hoc: mikr.us's NOOBS script `chce_dockera.sh` (github.com/unkn0w/noobs) does it, but the steps are not owned, reviewed, or idempotent in this repo.
- Host-specific topology is sensitive: hostnames, SSH ports and key paths must NOT appear in any git repo. Deployment must run FROM the operator host via `ansible-playbook`, explicitly NOT from GitHub Actions — the repo's `.github/workflows/ci.yml` must remain untouched (it only publishes images).
- The stack itself already exists: Story 65's `docker-compose.prod.yml` and `docs/10-deployment.md`. This story automates bringing it up; it does not change it.

## Desired Outcome

Generic Ansible code under `infra/` in the kinhive repo. Only placeholder values (e.g. `your-host.example.com`) appear in the repo; real hostnames, SSH ports, user/key paths live outside git on the operator host (e.g. `<private-inventory>`).

1. `infra/ansible.cfg` — points at the out-of-repo inventory by default (overridable), sane defaults (roles path, no host-key prompting beyond the operator's control).
2. `infra/inventory/inventory.example.yml` — placeholder inventory: `ansible_host: your-host.example.com`, `ansible_user: root`, `ansible_port: "{{ 10000 + mikrus_id }}"` (mikr.us scheme, derived — never a literal port), `ansible_ssh_private_key_file` as a placeholder path, `mikrus_id: 0`. Comments state that the real inventory lives outside git (e.g. `<private-inventory>`).
3. `infra/group_vars/all.yml` — shared defaults: `ghcr_pat_file: <private-secrets>/ghcr_pat` (outside the repo), `kinhive_dir: /opt/kinhive`, GHCR username (`kinhive_image_owner`).
4. `infra/playbooks/site.yml` — runs the roles in order: base → docker → kinhive.
5. `infra/roles/base/` — set timezone `Europe/Warsaw`; ensure `ca-certificates` and `curl` are installed.
6. `infra/roles/docker/` — idempotent install of Docker via the OFFICIAL apt-repository method, exactly the steps of mikr.us's NOOBS script `chce_dockera.sh` (github.com/unkn0w/noobs):
   - remove conflicting packages: `docker.io docker-compose docker-compose-v2 docker-doc podman-docker containerd runc`;
   - install `ca-certificates` `curl`;
   - GPG key to `/etc/apt/keyrings/docker.asc` (mode `a+r`);
   - deb822 source `/etc/apt/sources.list.d/docker.sources` with `URIs: https://download.docker.com/linux/ubuntu`, `Suites: $UBUNTU_CODENAME`, `Components: stable`, `Signed-By: /etc/apt/keyrings/docker.asc`;
   - install `docker-ce docker-ce-cli containerd.io docker-buildx-plugin docker-compose-plugin`;
   - enable + start the `docker` service;
   - verify with `docker info`.
7. `infra/roles/kinhive/` — create `/opt/kinhive`; copy `docker-compose.prod.yml` from the repo checkout; generate `/opt/kinhive/.env` from `mikrus_id`: `IROH_BIND_PORT={{ 20000 + mikrus_id }}`, `WEB_PORT={{ 30000 + mikrus_id }}`, `BACKEND_STATS_PORT=46815`, `RUST_LOG=info`; `docker login ghcr.io` reading a PAT from the local secrets file outside the repo (variable `ghcr_pat_file`, default `<private-secrets>/ghcr_pat`; the task sets `no_log: true`); `docker compose pull` + `up -d`; log out of GHCR afterwards (`docker logout ghcr.io`) so the PAT is never persisted in `/root/.docker/config.json` on the hosts; verify the healthchecks are green.

## Migration Plan

1. Add `infra/ansible.cfg` and `infra/inventory/inventory.example.yml` (placeholders only; document the out-of-git real inventory convention).
2. Add `infra/group_vars/all.yml` with the shared defaults (`ghcr_pat_file`, `kinhive_dir`).
3. Add `infra/playbooks/site.yml` orchestrating the roles in order base → docker → kinhive.
4. Add `infra/roles/base/` (timezone `Europe/Warsaw`, `ca-certificates` + `curl`).
5. Add `infra/roles/docker/` mirroring `chce_dockera.sh` step for step (conflict removal, keyring, deb822 source, packages, service, `docker info`).
6. Add `infra/roles/kinhive/` (`/opt/kinhive`, compose copy, `.env` from `mikrus_id`, GHCR login with `no_log: true`, pull + up, healthcheck verification).
7. No application code, compose, or workflow changes: `docker-compose.prod.yml`, `docs/10-deployment.md` and `.github/workflows/ci.yml` stay exactly as they are (the stack is consumed as-is; CI keeps publishing images only).

## Verification

- Local gate: `ansible-playbook --syntax-check` on `infra/playbooks/site.yml` passes.
- Live gate: a real run on 2 Ubuntu 24.04 hosts — stack healthy (both service healthchecks green), ports listening (`ss` on `20000+mikrus_id` UDP and `30000+mikrus_id` TCP), and direct QUIC between the two hosts (no relay).
- Idempotence: a second `ansible-playbook` run reports no changes.
- Secret hygiene: the repo contains only placeholder values — no real hostname, SSH port, or key path anywhere in the tree.

## Risks

- **Wrong `mikrus_id` yields wrong ports** — the forwarded port mapping is pure arithmetic (`20000+ID`, `30000+ID`, SSH `10000+ID`); a mistyped ID points `.env` at ports that are not forwarded and peers relay instead of connecting directly. Mitigation: `.env` is generated from `mikrus_id` only (single source of truth); the live gate checks the ports are listening and QUIC is direct.
- **GHCR packages are private by default** — `docker compose pull` fails without `docker login ghcr.io` (Story 65). Mitigation: the kinhive role logs in from the PAT file; missing PAT file fails the task with a clear message (and stays silent via `no_log: true`).
- **Docker apt-repo drift** — upstream `download.docker.com` layout or codename changes could break the deb822 source. Mitigation: the source follows the official method as pinned by `chce_dockera.sh`; Suites uses the host's Ubuntu codename. UNMITIGATED beyond that (external dependency).
- **Accidental secret commits** — an operator could paste a real inventory or PAT into the repo. Mitigation: only placeholders ship in `infra/`; the secret-hygiene verification step greps the tree; real files live under `<private-infra>/` on the operator host.
- **`network_mode: host` drops container network isolation** — inherited from Story 65 and accepted (single-purpose VPS, exposure bounded by the mikr.us panel port forwarding).

## Out of Scope

- VPS provisioning (the mikr.us panel has no Terraform provider).
- CI-based deployment (deployment runs from the operator host via `ansible-playbook`; `.github/workflows/ci.yml` must remain untouched).
- Firewall changes (mikr.us panel port forwarding is the boundary).
- Monitoring.

## Acceptance Criteria

- [x] Given the repo, When `infra/` is inspected, Then it contains `ansible.cfg`, `inventory/inventory.example.yml`, `group_vars/all.yml`, `playbooks/site.yml`, and roles `base`, `docker`, `kinhive` — and only placeholder values appear (e.g. `your-host.example.com`, `mikrus_id: 0`), with no real hostname, SSH port, or key path anywhere.
- [x] Given `infra/inventory/inventory.example.yml`, When read, Then it defines a host with `ansible_host: your-host.example.com`, `ansible_user: root`, `ansible_port: "{{ 10000 + mikrus_id }}"`, a placeholder `ansible_ssh_private_key_file`, and `mikrus_id: 0`, and comments state that the real inventory lives outside git (e.g. `<private-inventory>`).
- [x] Given `infra/playbooks/site.yml`, When run, Then the roles execute in the order base → docker → kinhive.
- [x] Given `infra/roles/base/`, When it runs on a fresh Ubuntu 24.04 host, Then the timezone is `Europe/Warsaw` and `ca-certificates` and `curl` are installed.
- [x] Given `infra/roles/docker/`, When it runs, Then it removes conflicting packages (`docker.io docker-compose docker-compose-v2 docker-doc podman-docker containerd runc`), installs `ca-certificates` + `curl`, writes the GPG key to `/etc/apt/keyrings/docker.asc` with mode `a+r`, writes the deb822 source `/etc/apt/sources.list.d/docker.sources` (`URIs: https://download.docker.com/linux/ubuntu`, `Suites: $UBUNTU_CODENAME`, `Components: stable`, `Signed-By: /etc/apt/keyrings/docker.asc`), installs `docker-ce docker-ce-cli containerd.io docker-buildx-plugin docker-compose-plugin`, enables and starts the `docker` service, and verifies with `docker info` — matching mikr.us's NOOBS `chce_dockera.sh` (github.com/unkn0w/noobs).
- [x] Given `infra/roles/kinhive/`, When it runs with `mikrus_id`, Then it creates `/opt/kinhive`, copies `docker-compose.prod.yml` from the repo checkout, and generates `/opt/kinhive/.env` containing `IROH_BIND_PORT={{ 20000 + mikrus_id }}`, `WEB_PORT={{ 30000 + mikrus_id }}`, `BACKEND_STATS_PORT=46815`, `RUST_LOG=info`.
- [x] Given the GHCR login task, When it runs, Then it reads the PAT from `ghcr_pat_file` (default `<private-secrets>/ghcr_pat`, outside the repo) and the task sets `no_log: true`.
- [x] Given the stack, When the kinhive role completes, Then `docker compose pull` and `docker compose up -d` have run and both services' healthchecks are verified green.
- [x] Given the playbook, When checked locally, Then `ansible-playbook --syntax-check` passes.
- [x] Given 2 Ubuntu 24.04 hosts, When the playbook runs for real, Then the stack is healthy, the ports (`20000+mikrus_id` UDP, `30000+mikrus_id` TCP) are listening, and the two hosts hold a direct QUIC connection (no relay).
- [x] Given a host that already ran the playbook, When the playbook runs again, Then it reports no changes (idempotent).
- [x] Given the deployment process, When inspected, Then it runs from the operator host via `ansible-playbook` against the out-of-git inventory, and `.github/workflows/ci.yml` is untouched.
