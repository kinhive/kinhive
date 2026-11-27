## 2026-11-27 — docs(deploy): probe web health with the base-agnostic path

- Scope: `docs/10-deployment.md`, `docs/11-synology-deployment.md`, `docs/12-joiner-quickstart.md`, `docs/12-joiner-quickstart.pl.md`, this entry.
- Why lightweight: the NAS and joiner compose examples and one deployment sentence still named the distroless `/nodejs/bin/node` after `822bf516` (#557, PR #588) changed both production probes to `${KINHIVE_WEB_PROBE:-/proc/1/exe}`; a reader copying an example onto the published `node:26-slim` image gets a web container that reports `unhealthy`. Documentation only — no code, API, schema or wire change.
- Risk check: `docker compose config` on each extracted example resolves the web healthcheck to `CMD /proc/1/exe -e fetch(…/api/nodeInfo)`, so a copied file is healthy on either base; `git grep -n '/nodejs/bin/node' -- docs/` now names only the Dockerfile-entrypoint explanation, where the distroless path is still true; `pnpm check:spec-links` and `prettier --check` are clean.
- Follow-up: none.
