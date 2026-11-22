# REASONS Canvas: Ansible-Managed Deployment for Self-Hosted VPSes

## Linked Work Items

No GitHub issue — GGQPA-XXX placeholder

(Stories: 66 — this change; 63 — `IROH_BIND_PORT`; 64 — `secret.key`; 65 — `docker-compose.prod.yml` + `docs/10-deployment.md`. Analysis: `GGQPA-XXX-202610232205-[Analysis]-ansible-deployment-for-mikrus-hosts.md`.)

## R — Requirements

### Goal

Generic Ansible code under `infra/` deploys Story 65's production stack onto mikr.us VPSes via `ansible-playbook` run from the operator host — idempotent, with no hostname, SSH port, or key path in any git repo.

### In Scope

- `infra/ansible.cfg` — Ansible defaults for the project (roles path, inventory default overridable to the operator's out-of-repo inventory).
- `infra/inventory/inventory.example.yml` — placeholder inventory: `ansible_host: your-host.example.com`, `ansible_user: root`, `ansible_port: "{{ 10000 + mikrus_id }}"` (derived, never a literal port), placeholder `ansible_ssh_private_key_file`, `mikrus_id: 0`; comments state the real inventory lives outside git (e.g. `<private-inventory>`).
- `infra/group_vars/all.yml` — shared defaults: `ghcr_pat_file: <private-secrets>/ghcr_pat` (outside the repo), `kinhive_dir: /opt/kinhive`, `kinhive_image_owner` → `kinhive_image_owner`.
- `infra/playbooks/site.yml` — runs roles in order: base → docker → kinhive.
- `infra/roles/base/` — timezone `Europe/Warsaw`; ensure `ca-certificates` + `curl`.
- `infra/roles/docker/` — idempotent Docker install via the OFFICIAL apt-repository method, exactly the steps of mikr.us's NOOBS `chce_dockera.sh` (github.com/unkn0w/noobs): remove conflicting packages `docker.io docker-compose docker-compose-v2 docker-doc podman-docker containerd runc`; install `ca-certificates` `curl`; GPG key to `/etc/apt/keyrings/docker.asc` (mode `a+r`); deb822 source `/etc/apt/sources.list.d/docker.sources` with `URIs: https://download.docker.com/linux/ubuntu`, `Suites: $UBUNTU_CODENAME`, `Components: stable`, `Signed-By: /etc/apt/keyrings/docker.asc`; install `docker-ce docker-ce-cli containerd.io docker-buildx-plugin docker-compose-plugin`; enable + start `docker`; verify `docker info`.
- `infra/roles/kinhive/` — create `/opt/kinhive`; copy `docker-compose.prod.yml` from the repo checkout; generate `/opt/kinhive/.env` from `mikrus_id`: `IROH_BIND_PORT={{ 20000 + mikrus_id }}`, `WEB_PORT={{ 30000 + mikrus_id }}`, `BACKEND_STATS_PORT=46815`, `RUST_LOG=info`; `docker login ghcr.io` reading the PAT from `ghcr_pat_file` (default `<private-secrets>/ghcr_pat`, outside the repo) with `no_log: true` on the task; `docker compose pull` + `up -d`; verify both services' healthchecks are green.

### Out of Scope

- VPS provisioning (the mikr.us panel has no Terraform provider).
- CI-based deployment (deployment runs from the operator host via `ansible-playbook`; `.github/workflows/ci.yml` must remain untouched).
- Firewall changes (mikr.us panel port forwarding is the exposure boundary).
- Monitoring.

### Acceptance Criteria

- [ ] Given the repo, When `infra/` is inspected, Then it contains `ansible.cfg`, `inventory/inventory.example.yml`, `group_vars/all.yml`, `playbooks/site.yml`, and roles `base`, `docker`, `kinhive` — and only placeholder values appear (e.g. `your-host.example.com`, `mikrus_id: 0`), with no real hostname, SSH port, or key path anywhere.
- [ ] Given `infra/inventory/inventory.example.yml`, When read, Then it defines a host with `ansible_host: your-host.example.com`, `ansible_user: root`, `ansible_port: "{{ 10000 + mikrus_id }}"`, a placeholder `ansible_ssh_private_key_file`, and `mikrus_id: 0`, and comments state that the real inventory lives outside git (e.g. `<private-inventory>`).
- [ ] Given `infra/playbooks/site.yml`, When run, Then the roles execute in the order base → docker → kinhive.
- [ ] Given `infra/roles/base/`, When it runs on a fresh Ubuntu 24.04 host, Then the timezone is `Europe/Warsaw` and `ca-certificates` and `curl` are installed.
- [ ] Given `infra/roles/docker/`, When it runs, Then it removes conflicting packages (`docker.io docker-compose docker-compose-v2 docker-doc podman-docker containerd runc`), installs `ca-certificates` + `curl`, writes the GPG key to `/etc/apt/keyrings/docker.asc` with mode `a+r`, writes the deb822 source `/etc/apt/sources.list.d/docker.sources` (`URIs: https://download.docker.com/linux/ubuntu`, `Suites: $UBUNTU_CODENAME`, `Components: stable`, `Signed-By: /etc/apt/keyrings/docker.asc`), installs `docker-ce docker-ce-cli containerd.io docker-buildx-plugin docker-compose-plugin`, enables and starts the `docker` service, and verifies with `docker info` — matching mikr.us's NOOBS `chce_dockera.sh` (github.com/unkn0w/noobs).
- [ ] Given `infra/roles/kinhive/`, When it runs with `mikrus_id`, Then it creates `/opt/kinhive`, copies `docker-compose.prod.yml` from the repo checkout, and generates `/opt/kinhive/.env` containing `IROH_BIND_PORT={{ 20000 + mikrus_id }}`, `WEB_PORT={{ 30000 + mikrus_id }}`, `BACKEND_STATS_PORT=46815`, `RUST_LOG=info`.
- [ ] Given the GHCR login task, When it runs, Then it reads the PAT from `ghcr_pat_file` (default `<private-secrets>/ghcr_pat`, outside the repo) and the task sets `no_log: true`.
- [ ] Given the stack, When the kinhive role completes, Then `docker compose pull` and `docker compose up -d` have run and both services' healthchecks are verified green.
- [ ] Given the playbook, When checked locally, Then `ansible-playbook --syntax-check` passes.
- [ ] Given 2 Ubuntu 24.04 hosts, When the playbook runs for real, Then the stack is healthy, the ports (`20000+mikrus_id` UDP, `30000+mikrus_id` TCP) are listening, and the two hosts hold a direct QUIC connection (no relay).
- [ ] Given a host that already ran the playbook, When the playbook runs again, Then it reports no changes (idempotent).
- [ ] Given the deployment process, When inspected, Then it runs from the operator host via `ansible-playbook` against the out-of-git inventory, and `.github/workflows/ci.yml` is untouched.

### Non-functional Requirements

- Performance: a run touches only what differs (idempotence — second run reports no changes); no builds on the targets (images are pulled from GHCR, per Story 65).
- Security: zero host topology or secrets in git (placeholders only); PAT read from `ghcr_pat_file` outside the repo with `no_log: true`; SSH as `root` with key auth (key path only in the out-of-git inventory).
- Observability: Ansible task output is the primary signal; `docker info` as install verification; container healthchecks gate stack readiness; `RUST_LOG=info` per Story 65.

## E — Entities

```mermaid
classDiagram
    class AnsibleInventory {
      +string ansible_host
      +string ansible_user
      +string ansible_port
      +string ansible_ssh_private_key_file
      +int mikrus_id
    }
    class OperatorHost {
      +string inventory_path
      +string secrets_dir
    }
    class SecretsFile {
      +string ghcr_pat_file
    }
    class SitePlay {
      +list role_order
    }
    class RoleBase {
      +string timezone
    }
    class RoleDocker {
      +string apt_source
    }
    class RoleKinhive {
      +string kinhive_dir
    }
    class GeneratedEnv {
      +int IROH_BIND_PORT
      +int WEB_PORT
      +int BACKEND_STATS_PORT
      +string RUST_LOG
    }
    OperatorHost "1" *-- "1" AnsibleInventory : real values, outside git
    OperatorHost "1" *-- "1" SecretsFile : outside git
    SitePlay "1" --> "1" RoleBase : runs first
    SitePlay "1" --> "1" RoleDocker : runs second
    SitePlay "1" --> "1" RoleKinhive : runs third
    AnsibleInventory "1" --> "1" GeneratedEnv : mikrus_id derives ports
    RoleKinhive "1" --> "1" GeneratedEnv : writes /opt/kinhive/.env
    RoleKinhive ..> SecretsFile : reads PAT (no_log)
```

- **AnsibleInventory** — host entry consumed by Ansible; in-repo form is `inventory.example.yml` (placeholders only). Invariants: `mikrus_id` is the only per-host numeric input; `ansible_port` is derived (`10000 + mikrus_id`), never a literal; real entries live only on the operator host. Ownership: operator (out of git).
- **OperatorHost** — the operator host where `ansible-playbook` runs; holds `<private-inventory>` and `<private-secrets>/ghcr_pat`. Read-only reference for the repo; the repo only documents the convention.
- **SecretsFile** — GHCR PAT (`read:packages`). Invariant: never inside the repo; accessed with `no_log: true`.
- **SitePlay / RoleBase / RoleDocker / RoleKinhive** — the playbook and its three roles; ownership: `infra/playbooks/site.yml` + `infra/roles/*`. Invariant: execution order base → docker → kinhive.
- **GeneratedEnv** — `/opt/kinhive/.env`, derived deterministically from `mikrus_id` plus fixed values (`BACKEND_STATS_PORT=46815`, `RUST_LOG=info`). Invariant: matches the port table in `docs/10-deployment.md`.

## A — Approach

### Chosen Strategy

Additive infrastructure automation under a new `infra/` directory, executed from the operator host: `site.yml` chains base (timezone `Europe/Warsaw`, `ca-certificates` + `curl`) → docker (the official apt-repository install exactly as mikr.us's NOOBS `chce_dockera.sh`: conflict removal, keyring `/etc/apt/keyrings/docker.asc` mode `a+r`, deb822 `/etc/apt/sources.list.d/docker.sources`, `docker-ce` et al., enable+start, `docker info`) → kinhive (`/opt/kinhive`, copy `docker-compose.prod.yml` from the repo checkout, generate `.env` from `mikrus_id`, GHCR login from `ghcr_pat_file` with `no_log: true`, `docker compose pull` + `up -d`, healthcheck verification). Per-host data is exactly one variable (`mikrus_id`); hostnames, SSH ports, and key paths exist only in the operator's out-of-git inventory (`<private-inventory>`), with placeholder values (`your-host.example.com`, `mikrus_id: 0`) in the repo. The stack artifacts (Story 65's `docker-compose.prod.yml`, `docs/10-deployment.md`) and `.github/workflows/ci.yml` are consumed/untouched, never modified.

### Rejected Alternatives

- **GitHub Actions SSH deploy after image publish** — rejected: explicitly out of scope; deployment must run from the operator host; would require modifying `ci.yml` (forbidden) and pushing host topology into CI secrets.
- **Bash script wrapping `chce_dockera.sh` + runbook steps** — rejected: no idempotence guarantee (a hard requirement), no inventory model, hand-rolled secret handling.
- **Terraform / provisioning automation** — rejected: out of scope; the mikr.us panel has no Terraform provider.
- **Real inventory with placeholder hostnames committed and overridden via extra-vars** — rejected: the constraint is that no real values ever enter git; an example file plus out-of-repo real inventory is the clean separation.

### Migration / Rollout

- Purely additive: new `infra/` tree; nothing existing changes behavior; `ci.yml`, `docker-compose.prod.yml`, `docs/10-deployment.md` untouched.
- Rollout: `ansible-playbook --syntax-check` locally → run against host A (Ubuntu 24.04) → run against host B → confirm the live gate (healthchecks green, ports listening, direct QUIC between hosts) → re-run to confirm zero changes.
- Rollback: `docker compose down` on the affected host and/or revert the commit; the `backend-data` volume and `secret.key` (Story 64) are never touched by the playbook.

## S — Structure

### Module / Package Layout

- `infra/` — self-contained Ansible project (new; nothing like it exists in the repo today).
- `infra/inventory/` — example inventory (placeholders); real inventory outside git.
- `infra/group_vars/` — shared defaults for all hosts.
- `infra/playbooks/` — `site.yml` entry point.
- `infra/roles/{base,docker,kinhive}/` — role tasks (plus handlers where needed).

### New Files

- `infra/ansible.cfg` — project defaults (roles path; inventory default overridable to the operator's `<private-inventory>`).
- `infra/inventory/inventory.example.yml` — placeholder inventory (`your-host.example.com`, `mikrus_id: 0`, derived `ansible_port: "{{ 10000 + mikrus_id }}"`, placeholder key path) + comments on the out-of-git real inventory.
- `infra/group_vars/all.yml` — `ghcr_pat_file: <private-secrets>/ghcr_pat`, `kinhive_dir: /opt/kinhive`, `kinhive_image_owner` → `kinhive_image_owner`.
- `infra/playbooks/site.yml` — hosts: all; roles in order base → docker → kinhive.
- `infra/roles/base/tasks/main.yml` — timezone `Europe/Warsaw`; install `ca-certificates`, `curl`.
- `infra/roles/docker/tasks/main.yml` — the `chce_dockera.sh` step sequence (see O).
- `infra/roles/kinhive/tasks/main.yml` — `/opt/kinhive`, compose copy, `.env` generation, GHCR login, pull/up, healthcheck verification.

### Modified Files

- None. `.github/workflows/ci.yml`, `docker-compose.prod.yml`, `docs/10-deployment.md` are consumed as-is (constraint).

### External Contracts

- GHCR images pulled: `ghcr.io/baterja/kinhive-backend:latest`, `ghcr.io/baterja/kinhive-web:latest` (produced by the existing `ci.yml` Docker Image Publish job — unchanged).
- `.env` contract (matches `docker-compose.prod.yml` interpolation): `IROH_BIND_PORT`, `WEB_PORT`, `BACKEND_STATS_PORT`, `RUST_LOG`.
- apt: `https://download.docker.com/linux/ubuntu` (deb822 source, keyring `/etc/apt/keyrings/docker.asc`).
- mikr.us port scheme (per `docs/10-deployment.md`): SSH `10000+ID`, app `20000+ID` (UDP → `IROH_BIND_PORT`) and `30000+ID` (TCP → `WEB_PORT`).
- No API endpoints, message schemas, or DB tables added/changed.

## O — Operations

Infrastructure automation rather than application methods; the operations are the role task sequences. Each task is idempotent (declarative modules; `changed_when: false` on pure checks like `docker info`).

```yaml
# infra/playbooks/site.yml
- hosts: all
  become: true
  roles: [base, docker, kinhive] # order is contractual
```

**Role `base`** (preconditions: reachable SSH target, Ubuntu 24.04; postconditions: timezone `Europe/Warsaw`, `ca-certificates` + `curl` present; side effects: `timedatectl`/`/etc/localtime` change, apt installs; error modes: apt failure aborts the play).

**Role `docker`** — mirrors `chce_dockera.sh` step for step:

1. Remove conflicting packages (`docker.io docker-compose docker-compose-v2 docker-doc podman-docker containerd runc`) — `state: absent`, idempotent.
2. Install `ca-certificates` `curl` (idempotent).
3. Write GPG key to `/etc/apt/keyrings/docker.asc`, mode `a+r` (key material fetched per the official method; task mode set explicitly).
4. Write deb822 source `/etc/apt/sources.list.d/docker.sources`:
   ```yaml
   Types: deb
   URIs: https://download.docker.com/linux/ubuntu
   Suites: <host Ubuntu codename> # chce_dockera.sh's $UBUNTU_CODENAME
   Components: stable
   Signed-By: /etc/apt/keyrings/docker.asc
   ```
   (Codename comes from the Ansible fact for the target's Ubuntu release — same value `chce_dockera.sh` substitutes.)
5. Install `docker-ce docker-ce-cli containerd.io docker-buildx-plugin docker-compose-plugin` (apt cache updated when the source changes — handler-driven).
6. Enable + start service `docker`.
7. <!-- prettier-ignore -->
   Verify `docker info` (`changed_when: false`).
   Error modes: any failed step aborts the play before the stack is touched; an existing Docker install from another source is removed by step 1 first.

**Role `kinhive`** (preconditions: role `docker` succeeded; `mikrus_id` defined in inventory; `ghcr_pat_file` exists on the operator host):

1. `file:` create `{{ kinhive_dir }}` (`/opt/kinhive`).
2. `copy:` `docker-compose.prod.yml` from the repo checkout (the playbook's checkout on the operator host) to `/opt/kinhive/docker-compose.prod.yml`.
3. `template:` `/opt/kinhive/.env` from `mikrus_id`:
   ```
   IROH_BIND_PORT={{ 20000 + mikrus_id }}
   WEB_PORT={{ 30000 + mikrus_id }}
   BACKEND_STATS_PORT=46815
   RUST_LOG=info
   ```
4. GHCR login: read the PAT from `ghcr_pat_file` (default `<private-secrets>/ghcr_pat`, outside the repo) on the operator host and run `docker login ghcr.io` on the target — **`no_log: true` on the task**; guarded so re-login is not reported as a change (idempotence). Error modes: missing PAT file fails with a clear message; login failure aborts before pull.
5. `docker compose pull` + `docker compose up -d` in `/opt/kinhive`.
6. <!-- prettier-ignore -->
   Verify both services' healthchecks are green (backend `/usr/local/bin/health-probe`, web node fetch per `docker-compose.prod.yml`); fail the play otherwise.
   Side effects: the `backend-data` volume is created on first `up` (holds Iroh data + Story 64's `secret.key` — never deleted by this role).

Call sequence (operator): copy/point at the real inventory (`<private-inventory>`) → `ansible-playbook infra/playbooks/site.yml` → re-run to confirm zero changes. Live gate (Story 66 Verification): 2 Ubuntu 24.04 hosts healthy, `20000+mikrus_id` UDP and `30000+mikrus_id` TCP listening, direct QUIC between hosts.

## N — Norms

- Ansible conventions introduced by this change (no prior IaC exists): declarative modules over shell where possible (`ansible.builtin.*` FQCN), handlers for service restarts/apt-cache refresh, `no_log: true` on any task touching secrets, one role per concern (base/docker/kinhive).
- Compose/env names must match `docker-compose.prod.yml` exactly (Story 65's contract; cite it in role comments) — same norm that governed the prod compose against `docker-compose.yml`.
- Docs/spec cross-references use the repo's real names: `docs/10-deployment.md` (port scheme), `specs/endpoint-runtime.md` § "UDP Bind Port Pinning", Story 64's `secret.key`.
- Secret hygiene norm: real values live under `<private-infra>/` on the operator host; the repo carries only placeholders (`your-host.example.com`, `mikrus_id: 0`).
- CI conventions honored by non-interference: `.github/workflows/ci.yml` untouched.
- SPDD: full flow (this Canvas); commit trailers `SPDD: full` + `Instructions-Read` when implementing.

## S — Safeguards

### Unit Tests

- N/A — no application code changes.

### Integration / Contract Tests

- `ansible-playbook --syntax-check` on `infra/playbooks/site.yml` (local gate; runs in the build container — no docker daemon needed).
- Idempotence gate: second `ansible-playbook` run on the test hosts reports no changes.
- Live gate: real run on 2 Ubuntu 24.04 hosts — both healthchecks green, `ss` shows `20000+mikrus_id` UDP + `30000+mikrus_id` TCP listening, direct QUIC between the hosts (no relay).
- Optional (proposed, not mandated by the brief): `ansible-lint` on `infra/`; YAML parse of `inventory.example.yml`.

### Static / Lint Rules

- Secret-hygiene grep: no hostname/SSH-port/key-path literals in the repo — only placeholder values (`your-host.example.com`, `mikrus_id: 0`, placeholder key path).
- Pre-commit gates: prettier (YAML/Markdown formatting), SPDD hooks.

### Observability

- Ansible task output (per-task changed/ok/failed) as the deployment signal; `docker info` verifies the Docker install; container healthchecks gate stack readiness; `RUST_LOG=info` for backend logs (Story 65).

### Rollback Plan

- Revert the commit (removes `infra/`; nothing existing changes behavior). On a bad host state: `docker compose down` in `/opt/kinhive` and redeploy pinned to the previous `sha-<short sha>` GHCR tag (already published by the existing `ci.yml` job). The `backend-data` volume and `secret.key` are never touched by the playbook.

## Consistency Findings

- Every entity in **E** appears in **O**: AnsibleInventory (feeds `mikrus_id` into the `.env` template and `ansible_port` derivation), OperatorHost/SecretsFile (the GHCR login task's `ghcr_pat_file` read, `no_log: true`), SitePlay + the three roles (full task sequences), GeneratedEnv (the `.env` template).
- Every file in **S (Structure)** appears in **O**: `site.yml` (play definition), `ansible.cfg` / `inventory.example.yml` / `group_vars/all.yml` as the operator call sequence inputs, each role's tasks (base brief, docker step-by-step, kinhive step-by-step).
- Every acceptance criterion in **R** maps to **S (Safeguards)**: structure/placeholder criteria → syntax-check + secret-hygiene grep; role behavior → live-gate checks on the 2 hosts; idempotence → second-run gate; `ci.yml` untouched → structural (no modified files listed).
- No contradiction between **A** and **O**: the login idempotence guard in **O** operationalizes the idempotence requirement declared in **R**; the `.env` arithmetic in **O** is exactly the `mikrus_id` mapping declared in **A** and `docs/10-deployment.md`.
- No contradictions found between the design brief and repo facts: `docker-compose.prod.yml` and `docs/10-deployment.md` exist as described (Story 65, verified in the working tree); no `infra/` or Ansible content exists today, so the change is purely additive.
