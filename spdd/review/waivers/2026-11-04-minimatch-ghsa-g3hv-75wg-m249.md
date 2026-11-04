## 2026-11-04 — build(deps): force minimatch 11.0.1 for the eslint chain

- Scope: `pnpm-workspace.yaml` (scoped `overrides` entry), `pnpm-lock.yaml`.
- Why lightweight: dependency resolution only. GHSA-g3hv-75wg-m249 (moderate) covers
  minimatch `>=7.0.0 <11.0.1`; the tree resolves 10.2.6 through `@eslint/config-array@0.23.5`
  (used by `eslint` and `@typescript-eslint/*`). No pinned version of that chain is patched
  yet — `@eslint/config-array@0.23.5` is the latest release and still asks for `^10.2.4` —
  so the fix is an override, not a bump.
- Risk check: the override is scoped to `minimatch@>=7`, so `@redocly/openapi-core` keeps its
  exact 5.1.9 pin, which is outside the advisory's range; the blanket `<10.2.3` override that
  Story 22 dropped had silently moved it to 10.2.6, and this change does not repeat that.
  Verified on the new lockfile: `@eslint/config-array` resolves minimatch 11.0.1, `pnpm lint`
  is green, `prettier --check pnpm-workspace.yaml` is clean, and the web unit suite passes
  238/238. minimatch 11 still matches the ignore/glob forms ESLint relies on (`**/*.ts`,
  negation, extglob) in a direct call.
- Follow-up: drop the override once `@eslint/config-array` moves to minimatch 11 itself; the
  alert stays open until then.
