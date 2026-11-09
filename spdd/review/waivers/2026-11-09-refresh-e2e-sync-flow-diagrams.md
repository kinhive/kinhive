## 2026-11-09 — docs(e2e): refresh the sync-flow diagrams

- Scope: `docs/e2e-sync-flow-diagram.md`, `docs/07-testing-strategy.md` (one cross-link).
- Why lightweight: docs-only refresh. The diagrams now name the current ALPN, watcher/read-sync timer defaults, snapshot column and claim event set; no code, API, schema or normative spec changes.
- Risk check: all 11 Mermaid blocks re-rendered successfully; `pnpm exec prettier --check` passes. `pnpm check:spec-links` still reports one pre-existing duplicate `AUTH-022` in `specs/authorization.md`, untouched by this change.
- Follow-up: none.
