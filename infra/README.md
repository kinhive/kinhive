# infra/ — Ansible deployment for Kinhive

Idempotent host setup + stack deployment, run **from the operator's machine**
(not from CI). See `docs/10-deployment.md` § "Automated deployment with Ansible".

## Layout

- `inventory/inventory.example.yml` — placeholders only. The **real** inventory
  (hostnames, SSH ports, key paths) lives outside git, e.g. `<private-inventory>`.
- `playbooks/site.yml` — `base` → `docker` → `kinhive` → `proxy`.
- `playbooks/deploy.yml` — deploy one published image tag (`-e kinhive_image_tag=<tag>`).
- `playbooks/rollback.yml` — redeploy the release each host recorded as previous.
- `playbooks/release-status.yml` — print the recorded releases.
- `playbooks/group_vars/all.yml` — shared, non-secret settings (kept next to the
  playbook file so Ansible loads it).
- `roles/base` — timezone, prerequisite packages and the host firewall (`ufw`:
  allow SSH + `WEB_PORT` + `IROH_BIND_PORT`, default deny the rest; disable with
  `kinhive_firewall_enabled: false`).
- `roles/docker` — Docker Engine via the official apt repository (same steps as
  mikr.us's NOOBS `chce_dockera.sh`; no `curl | sh`).
- `roles/kinhive` — `/opt/kinhive` with the `docker-compose.prod.yml` the role installs (whose
  application image defaults are the published `:latest` tags; the bridge network's subnets and
  publish addresses default in the file and are overridable from `.env`), the deploy gate and the
  release-record helper next to it, `.env` with ports derived from `mikrus_id` (Iroh `20000+ID`,
  web UI published on loopback, pinned `BACKEND_ADMIN_TOKEN`, the digest of the release it
  deployed), GHCR login (PAT read from a file outside git, `no_log`), a one-time move of state out
  of a volume that shadows `/data/iroh`, the release plan (a tag — `latest` by default — resolved
  to digests, or the previous record for a rollback), a verified pre-deploy archive of the data
  volume, `compose pull && up -d`, health checks, the deploy gate (drift fails the play) and the
  release record (`docs/10-deployment.md` § Releasing images and § Rolling back).
- `roles/proxy` — owner-only web access (Story 72): Caddy with HTTP basic auth
  on the public web port (`30000+ID`), reverse-proxying to the web UI on
  loopback and injecting the pinned admin token upstream. Any other `Host`
  header gets its connection closed. Renders the 0600 Caddyfile from the
  out-of-git secrets (owner pair plus optional extra logins from
  `web_basic_auth_extra_<host>`), validates it, starts the `proxy` compose
  profile and verifies the challenge. Access requests are logged to stdout with
  the authenticated login (`user_id`), credential headers stripped. Disable
  with `proxy_enabled: false`.
- `tests/` — local smoke test for the release flow. Not a deploy: it runs the role
  against a throwaway registry and two fixture releases on the machine it runs on
  (`infra/tests/release-local.sh`).

## Usage

```bash
ansible-playbook -i <private-inventory> playbooks/site.yml
scripts/release.sh deploy                 # latest — the newest published images
scripts/release.sh deploy sha-1a2b3c4     # pin one build (or: ansible-playbook … -e kinhive_image_tag=sha-1a2b3c4)
scripts/release.sh rollback
scripts/release.sh status
```

Requirements: `ansible-core` on the operator machine; SSH root access to the
hosts; a GitHub PAT with `read:packages` at the path in `ghcr_pat_file`; the
owner web-access secrets at the paths in `proxy_basic_auth_user_file`,
`proxy_basic_auth_hash_file` and `backend_admin_token_file`
(`docs/10-deployment.md` § "Owner-only web access").

The compose file's application images default to the published `:latest` tags; the
repository records no digests (`bash scripts/check-image-pins.sh` fails when one is added
back). A deploy resolves its tag — `latest` when none is given — to digests per host,
writes them into `<kinhive_dir>/.env` and `<kinhive_dir>/deploy-state.json`, and the
deploy gate compares the running containers with that record. Re-measure a host at any
time with `/opt/kinhive/deploy-gate.sh`; a manual stack records the same pair with
`release-state.sh pin`.

Secrets never belong in this repository — host data and tokens stay in the
private inventory directory.
