## 2026-10-25 — fix(web): parse BACKEND_STATS_HOST defensively and probe /api on deploy

- Scope: docker-compose.prod.yml, packages/web/src/server.mts, packages/web/src/server.test.mts, infra/roles/kinhive/tasks/main.yml, specs/web-infrastructure.md, docs/10-deployment.md
- Why lightweight: Bugfix with a clear root cause (ARCH-014) — `BACKEND_STATS_HOST` is a backend bind-list feature whose comma syntax broke the web proxy's single-host URL interpolation, silently deadening `/api` on every deploy. Fix parses the first entry defensively (bracketing IPv6), fails startup on malformed values, and binds the proxy contract to a deploy-time `/api/nodeInfo` probe (WEBPROXY-001/002).
- Risk check: `pnpm --filter @kinhive/web test:unit` (147 passed) and `test:integration` (22 passed, incl. 5 new `parseBackendStatsHost` cases); prettier + eslint clean. No backend (Rust) changes.
- Follow-up: Story 77 in `requirements/` will carry the full narrative; this commit lands the fix ahead of any Ansible deploy because the deploy itself is what turns the latent bug live.
