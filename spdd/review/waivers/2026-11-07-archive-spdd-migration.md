## 2026-11-07 — docs(spdd): archive the SPDD migration plan

- Scope: `docs/spdd-migration.md` (stub), `spdd/archive/spdd-migration.md` (moved record), `.github/copilot-instructions.md` (Reference Docs label), `docs/spdd-guideline-audit-checklist.md` (scope note).
- Why lightweight: docs-only move. The historical record is preserved; the only edit inside it is one relative link so the "current workflow" pointer still resolves from `spdd/archive/`. No code, behaviour, API, schema or normative spec changes.
- Risk check: the new stub points at the current workflow, `AGENTS.md`, the norms templates and the living specs; the archive is not linked as current guidance. Ran `pnpm check:spec-links` and a repo-wide grep for `spdd-migration` references.
- Follow-up: none.
