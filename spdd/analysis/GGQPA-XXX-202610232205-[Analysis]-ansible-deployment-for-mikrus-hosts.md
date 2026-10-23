# Analysis: Ansible-Managed Deployment for Self-Hosted VPSes

## Business Input

Source: authoritative design brief supplied by the user (free text) for the change "Ansible-managed deployment for self-hosted VPSes", Story 66 (`requirements/[User-story-66]ansible-deployment-for-mikrus-hosts.md`, to be written alongside this analysis). Consolidated:

- **Goal** — generic Ansible code under `infra/` in the kinhive repo deploys Story 65's production stack onto mikr.us VPSes, run from the operator host via `ansible-playbook` (explicitly NOT GitHub Actions), with all host-specific data kept out of git.
- **In-scope items** — `infra/ansible.cfg`; `infra/inventory/inventory.example.yml` (placeholders like `your-host.example.com`, `mikrus_id: 0`); `infra/group_vars/all.yml`; `infra/playbooks/site.yml` (roles in order base → docker → kinhive); `infra/roles/base/` (timezone `Europe/Warsaw`, `ca-certificates` + `curl`); `infra/roles/docker/` (idempotent official apt-repository Docker install, exactly the steps of mikr.us's NOOBS `chce_dockera.sh`, github.com/unkn0w/noobs); `infra/roles/kinhive/` (`/opt/kinhive`, copy `docker-compose.prod.yml`, generate `.env` from `mikrus_id`, GHCR login from an out-of-repo PAT file with `no_log: true`, `docker compose pull` + `up -d`, healthcheck verification).
- **Out-of-scope items** — VPS provisioning (the mikr.us panel has no Terraform provider); CI-based deployment (`.github/workflows/ci.yml` must remain untouched); firewall changes; monitoring.
- **Constraints** — no VPS hostname, SSH port, or key path may appear in ANY git repo (placeholders only); real inventory lives outside git on the operator host (e.g. `<private-inventory>`); deployment runs FROM the operator host via `ansible-playbook`; the stack comes from Story 65's `docker-compose.prod.yml` and `docs/10-deployment.md` unchanged; the per-host variable is `mikrus_id` (mikr.us 3-digit IDs: SSH `10000+ID`, app ports `20000+ID` and `30000+ID`); the Docker install must follow the official apt-repository method as in `chce_dockera.sh`; verification = `ansible-playbook --syntax-check` + a real run on 2 Ubuntu 24.04 hosts + idempotence (second run reports no changes).

## Linked Work Items

No GitHub issue — GGQPA-XXX placeholder

(Story references: Story 66 — this change; Story 63 — `IROH_BIND_PORT` (`specs/endpoint-runtime.md` § "UDP Bind Port Pinning", `packages/backend/tests/iroh_bind_port.rs`); Story 64 — persistent node identity `secret.key` (`packages/backend/tests/node_identity.rs`); Story 65 — `docker-compose.prod.yml` + `docs/10-deployment.md`.)

## Project Fingerprint

- pnpm/turbo monorepo; Rust backend (`packages/backend`, axum + Iroh/SQLite/Cedar) and TypeScript web (`packages/web`, Ripple/TSRX; Node 24 per `.nvmrc`).
- Entry points: `backend-rs` binary (API + Iroh P2P), web `node --experimental-transform-types src/server.mts`, `health-probe` (container healthcheck).
- Testing: cargo-nextest (`packages/backend/tests/`), vitest (web), Playwright compose e2e. No Ansible or infrastructure-as-code exists anywhere in the repo today (verified by search).
- CI: `.github/workflows/ci.yml` (quality, integration/e2e, docker build + compose e2e, Docker Image Publish) — deployment is deliberately NOT added here.
- Persistence/integration surfaces: SQLite + Iroh data under `IROH_DATA_DIR` (`/data/iroh`), QUIC/UDP P2P (Iroh), GHCR images.

## Relevant Codebase Surface

- `docker-compose.prod.yml` — the production stack Story 65 defined (backend + web, `network_mode: host`, `backend-data` volume); the kinhive role copies this exact file to `/opt/kinhive` and drives it — consumed as-is, never modified.
- `docs/10-deployment.md` — the manual runbook being automated: mikr.us port scheme (`10000+ID`=SSH, `20000+ID` and `30000+ID` forward TCP+UDP, five extra panel ports TCP-only, shared public IPv4 + own IPv6), the `.env` contract (`IROH_BIND_PORT`, `WEB_PORT`, `BACKEND_STATS_PORT=46815`), GHCR login (PAT `read:packages` or public packages), `docker compose pull && up -d`, `/data` backups as node-identity backups (Story 64's `secret.key`).
- `.github/workflows/ci.yml` — image source only (Docker Image Publish job pushes `ghcr.io/baterja/kinhive-backend` / `-web`); explicitly untouched by this change (constraint: deployment is not CI-based).
- `specs/endpoint-runtime.md` § "UDP Bind Port Pinning" + `packages/backend/tests/iroh_bind_port.rs` — the `IROH_BIND_PORT` contract that the generated `.env` pins to the host's forwarded UDP port.
- `packages/backend/tests/node_identity.rs` + Story 64 — `secret.key` in the `backend-data` volume; drives the backup caveat for `/opt/kinhive`.
- `infra/` — absent today (verified: no directory, no Ansible/YAML playbook content anywhere in the tree); this change introduces it as a self-contained Ansible project.

## Domain Concepts

### Reuse

- **The prod stack and its env contract** — `docker-compose.prod.yml` services `backend`/`web` and env `IROH_DATA_DIR`, `IROH_BIND_PORT`, `WEB_PORT`, `BACKEND_STATS_PORT`, `BACKEND_STATS_HOST`, `RUST_LOG` are already defined (Story 65); the playbook only materializes them per host.
- **GHCR images as the artifact** — the existing `ci.yml` Docker Image Publish job remains the image source; Ansible only pulls.
- **mikr.us port scheme** — `10000+ID` (SSH), `20000+ID` / `30000+ID` (TCP+UDP), documented in `docs/10-deployment.md`; `mikrus_id` is the single per-host variable.

### Extend

- **Deployment knowledge** — from a manual runbook (`docs/10-deployment.md`) to executable, idempotent automation (`infra/`); the runbook's arithmetic (`20000+ID`, `30000+ID`) becomes Jinja in one place instead of hand-copied literals.

### Introduce

- **Ansible project under `infra/`** — new concept (no IaC exists in the repo): `ansible.cfg`, example inventory, `group_vars`, `site.yml`, roles base/docker/kinhive. Justified: the operator runs `ansible-playbook` from the operator host against multiple VPSes; a playbook gives idempotence and reviewable steps, which the ad-hoc `chce_dockera.sh` + manual runbook do not.
- **Out-of-git secrets/inventory pattern** — real inventory (hostnames, SSH ports, user root, key path) and the GHCR PAT live on the operator host (`<private-infra>/…`); the repo carries only placeholders. Justified by the hard constraint that host topology never enters git.

### Business Rules

- Hostnames, SSH ports, and key paths never appear in any git repo — only placeholder values (`your-host.example.com`, `mikrus_id: 0`, placeholder key path).
- Deployment runs from the operator host via `ansible-playbook`; `.github/workflows/ci.yml` remains untouched (no CI-based deployment).
- Port derivation is pure arithmetic on `mikrus_id` (3-digit mikr.us IDs): `IROH_BIND_PORT = 20000 + mikrus_id`, `WEB_PORT = 30000 + mikrus_id`, SSH `10000 + mikrus_id`; `BACKEND_STATS_PORT=46815`, `RUST_LOG=info` are fixed (matches `docs/10-deployment.md`).
- Docker is installed only via the official apt-repository method, exactly as mikr.us's NOOBS `chce_dockera.sh` (github.com/unkn0w/noobs): remove conflicting packages (`docker.io docker-compose docker-compose-v2 docker-doc podman-docker containerd runc`), `ca-certificates` + `curl`, GPG key `/etc/apt/keyrings/docker.asc` (mode `a+r`), deb822 `/etc/apt/sources.list.d/docker.sources` (`URIs: https://download.docker.com/linux/ubuntu`, `Suites: $UBUNTU_CODENAME`, `Components: stable`, `Signed-By: /etc/apt/keyrings/docker.asc`), install `docker-ce docker-ce-cli containerd.io docker-buildx-plugin docker-compose-plugin`, enable + start `docker`, verify `docker info`.
- The GHCR PAT comes from a local secrets file outside the repo (`ghcr_pat_file`, default `<private-secrets>/ghcr_pat`) and the login task must set `no_log: true`.
- Automation must be idempotent: a second run reports no changes.

## Strategic Approach

### Candidates

1. **Generic Ansible under `infra/`, run from the operator host (recommended).** `site.yml` runs base → docker → kinhive; the per-host input is `mikrus_id`; secrets and real inventory stay in `<private-infra>/` outside git. Effort: M.
2. **Bash script mirroring `chce_dockera.sh` + the runbook.** Rejected: no idempotence guarantee (a stated requirement), no inventory model for N hosts, secrets handling and error reporting are hand-rolled.
3. **CI auto-deploy (GitHub Actions over SSH) after image publish.** Rejected: explicitly out of scope by constraint; would force host topology and keys into CI secrets and change `ci.yml`, which must remain untouched.

### Recommendation

Candidate 1.

### Rationale

Ansible is the only candidate that satisfies every constraint simultaneously: idempotence (second run = no changes), an inventory model that keeps host specifics out of git, execution from the operator host, and a reviewable mapping of the existing runbook's steps. The stack itself is already done (Story 65), so the change is purely additive automation around unchanged artifacts.

## Risks & Gaps

### Technical Risks

- **Wrong `mikrus_id` → wrong ports.** Mitigation: `.env` is generated from `mikrus_id` in one task (single source of truth); the live gate verifies ports listening and direct QUIC.
- **Docker apt-repo drift** (upstream layout/codename changes). Mitigation: source mirrors the pinned `chce_dockera.sh` steps with `Suites: $UBUNTU_CODENAME` per host. UNMITIGATED beyond that (external dependency).
- **GHCR private packages break pulls** if login fails. Mitigation: kinhive role logs in from `ghcr_pat_file` (`no_log: true`); missing file fails loudly; Story 65's make-packages-public alternative still documented in `docs/10-deployment.md`.
- **Non-idempotent GHCR login** (`docker login` always reports "changed"). Mitigation: guard with `changed_when`/`creates`-style idempotence handling so the second run reports no changes.

### Product Risks

- **Drift between the playbook's `.env` values and `docs/10-deployment.md`'s port table.** Mitigation: both derive from the same `mikrus_id` arithmetic; cite the doc from the role comments.
- **Accidental secret commit** (operator pastes real inventory/PAT into the repo). Mitigation: only placeholders ship in `infra/`; verification includes a repo hygiene grep.

### Knowledge Gaps

- The exact current contents of `chce_dockera.sh` (github.com/unkn0w/noobs) are taken from the design brief's step list, which is authoritative; if upstream changes, the role intentionally tracks the brief's pinned behavior.
- mikr.us base-image details beyond "Ubuntu 24.04" (preinstalled packages, apt mirror quirks) are unknown until the live run.

### Open Questions

1. **[RESOLVED]** Where the real inventory lives — `<private-inventory>` on the operator host (documented convention, not enforced by tooling).
2. **[RESOLVED]** GHCR login username — a `kinhive_image_owner` → `kinhive_image_owner` variable in `group_vars/all.yml` (operator fills it on their host); the PAT stays in `ghcr_pat_file`.

## Ready-for-Canvas Checklist

- [x] Goal unambiguous
- [x] In/out of scope defined
- [x] Concepts mapped to code
- [x] Approach chosen
- [x] Open questions resolved or explicitly deferred
