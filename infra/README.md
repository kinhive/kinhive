# infra/ — Ansible deployment for Kinhive

Idempotent host setup + stack deployment, run **from the operator's machine**
(not from CI). See `docs/10-deployment.md` § "Automated deployment with Ansible".

## Layout

- `inventory/inventory.example.yml` — placeholders only. The **real** inventory
  (hostnames, SSH ports, key paths) lives outside git, e.g. `<private-inventory>`.
- `playbooks/site.yml` — `base` → `docker` → `kinhive` → `proxy`.
- `playbooks/group_vars/all.yml` — shared, non-secret settings (kept next to the
  playbook file so Ansible loads it).
- `roles/base` — timezone, prerequisite packages and the host firewall (`ufw`:
  allow SSH + `WEB_PORT` + `IROH_BIND_PORT`, default deny the rest; disable with
  `kinhive_firewall_enabled: false`).
- `roles/docker` — Docker Engine via the official apt repository (same steps as
  mikr.us's NOOBS `chce_dockera.sh`; no `curl | sh`).
- `roles/kinhive` — `/opt/kinhive` with `docker-compose.prod.yml`, `.env`
  with ports derived from `mikrus_id` (Iroh `20000+ID`, web UI on loopback,
  pinned `BACKEND_ADMIN_TOKEN`), GHCR login (PAT read from a file outside git,
  `no_log`), `compose pull && up -d`, health checks.
- `roles/proxy` — owner-only web access (Story 72): Caddy with HTTP basic auth
  on the public web port (`30000+ID`), reverse-proxying to the web UI on
  loopback and injecting the pinned admin token upstream. Any other `Host`
  header gets its connection closed. Renders the 0600 Caddyfile from the
  out-of-git secrets (owner pair plus optional extra logins from
  `web_basic_auth_extra_<host>`), validates it, starts the `proxy` compose
  profile and verifies the challenge. Access requests are logged to stdout with
  the authenticated login (`user_id`), credential headers stripped. Disable
  with `proxy_enabled: false`.

## Usage

```bash
ansible-playbook -i <private-inventory> playbooks/site.yml
```

Requirements: `ansible-core` on the operator machine; SSH root access to the
hosts; a GitHub PAT with `read:packages` at the path in `ghcr_pat_file`; the
owner web-access secrets at the paths in `proxy_basic_auth_user_file`,
`proxy_basic_auth_hash_file` and `backend_admin_token_file`
(`docs/10-deployment.md` § "Owner-only web access").

Secrets never belong in this repository — host data and tokens stay in the
private inventory directory.
