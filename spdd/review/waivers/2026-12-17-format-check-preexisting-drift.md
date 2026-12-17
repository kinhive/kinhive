## 2026-12-17 — style: fix pnpm format:check drift on 11 pre-existing files

- Scope: `.devcontainer/devcontainer-lock.json`, `docs/10-deployment.md`, six `spdd/analysis/` files, two `spdd/archive/` waiver logs, one `spdd/prompt/` file
- Why lightweight: formatting-only `prettier --write` on pre-existing files; no prose, code or behaviour change
- Risk check: every changed line is identical modulo whitespace (table padding and delimiter width, tab indentation, two blank-line runs); `pnpm format:check` and `pnpm lint` exit 0; nothing under `packages/*/src/`, `packages/backend/tests/` or `tests/e2e/` is touched, so no backend suite is owed
- Follow-up: none.
