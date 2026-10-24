# infra/ — Ansible deployment for Kinhive

Idempotent host setup + stack deployment, run **from the operator's machine**
(not from CI). See `docs/10-deployment.md` § "Automated deployment with Ansible".

## Layout

- `inventory/inventory.example.yml` — placeholders only. The **real** inventory
  (hostnames, SSH ports, key paths) lives outside git, e.g. `<private-inventory>`.
- `playbooks/site.yml` — `base` → `docker` → `kinhive`.
- `roles/base` — timezone, prerequisite packages and the host firewall (`ufw`:
  allow SSH + `WEB_PORT` + `IROH_BIND_PORT`, default deny the rest; disable with
  `kinhive_firewall_enabled: false`).
- `roles/docker` — Docker Engine via the official apt repository (same steps as
  mikr.us's NOOBS `chce_dockera.sh`; no `curl | sh`).
- `roles/kinhive` — `/opt/kinhive` with `docker-compose.prod.yml`, `.env`
  with ports derived from `mikrus_id` (Iroh `20000+ID`, web `30000+ID`), GHCR
  login (PAT read from a file outside git, `no_log`), `compose pull && up -d`,
  health checks.

## Usage

```bash
ansible-playbook -i <private-inventory> playbooks/site.yml
```

Requirements: `ansible-core` on the operator machine; SSH root access to the
hosts; a GitHub PAT with `read:packages` at the path in `ghcr_pat_file`.

Secrets never belong in this repository — host data and tokens stay in the
private inventory directory.
