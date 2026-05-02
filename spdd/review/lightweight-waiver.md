# Lightweight SPDD Waiver

Use this file only for commits that intentionally skip full SPDD.
Update the entry for each commit where you rely on lightweight flow.

## Entry Template

- Date: YYYY-MM-DD
- Scope: paths changed
- Why lightweight: root-cause bugfix/docs/tooling/hotfix reason
- Risk check: why full REASONS canvas is unnecessary
- Follow-up: any prompt sync or doc updates required later

---

## 2026-05-02 — Multi-session refactoring + SPDD tooling bootstrap

- Scope: packages/backend, packages/web, scripts/hooks, .husky, .github/copilot-instructions.md
- Why lightweight: five targeted bug fixes and two UI improvements with clear root cause; no new domain concepts. SPDD enforcement tooling itself bootstraps the process. Mount filter, ticket reuse, TicketsTab map, theme prefs, button labels, and hook scaffolding.
- Risk check: all changes are self-contained improvements with full test coverage (backend tests pass). No new external API contracts.
- Follow-up: once the first feature-level story is built post-bootstrap, use full SPDD flow.

