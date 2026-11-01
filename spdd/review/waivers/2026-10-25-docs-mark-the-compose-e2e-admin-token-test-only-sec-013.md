## 2026-10-25 — docs: mark the compose e2e admin token test-only (SEC-013)

- Scope: docker-compose.yml, docs/07-testing-strategy.md
- Why lightweight: Docs-only. The dev/test compose rig ships `BACKEND_ADMIN_TOKEN:-e2e-admin-token` (accepted for e2e; prod compose defaults to empty and the backend generates `admin.token`); the token is now labeled test-only in the compose file and the testing docs state the rig must never run on a reachable host.
- Risk check: comment and docs text only — no behavior change, no code staged.
- Follow-up: none.
