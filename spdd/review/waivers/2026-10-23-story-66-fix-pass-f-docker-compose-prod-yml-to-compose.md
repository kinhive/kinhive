## 2026-10-23 — Story 66 fix: pass `-f docker-compose.prod.yml` to compose commands

- Scope: infra/roles/kinhive/tasks/main.yml, infra/roles/kinhive/defaults/main.yml
- Why lightweight: Bugfix with a clear root cause — `docker compose` only auto-detects `compose.y[aml]`/`docker-compose.y[aml]`, so the installed `docker-compose.prod.yml` needs an explicit `-f` in the role's pull/up/ps commands. No design change.
- Risk check: Touches only the Ansible role's command lines (infra/, outside the runtime app). Root cause confirmed by the failing playbook output ("no configuration file provided: not found") after a successful GHCR login.
- Follow-up: none; the next playbook run verifies the fix end-to-end.
