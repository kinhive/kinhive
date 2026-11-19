# Lightweight Waiver Entry

## 2026-11-19 — docs(structure): repair stale repo tree and theme claims in docs/05

- Scope: `docs/05-project-structure-and-guidelines.md` only. No code or spec contract changes.
- Why lightweight: doc correction. The repository-structure block still showed `test_search_ui.spec.ts` at the repo root (the spec lives under `tests/e2e/` since the Playwright suite moved there) and `reconciler.rs` as a file (now the `reconciler/` module directory). The Theme System section described a `localStorage` key `theme-mode` (the code uses `theme`), a `utils/theme.mts` utility that does not exist (the logic lives in `components/ThemeToggle.tsrx`), a light-only default (the code falls back to `prefers-color-scheme`), and `bg-[var(--color-…)]` syntax (components use the Tailwind v4 `bg-(--color-…)` form). Each line was re-pointed at the current code.
- Risk check: prose-only edit in a guidance document; every corrected claim was verified against the current tree and source before writing (`ls` of `packages/backend/src/reconciler/`, `tests/e2e/`, `packages/web/src/client/components/ThemeToggle.tsrx`, `utils/__tests__/theme.test.mts`). `pnpm lint` / `pnpm format:check` unaffected.
- Follow-up: none.
