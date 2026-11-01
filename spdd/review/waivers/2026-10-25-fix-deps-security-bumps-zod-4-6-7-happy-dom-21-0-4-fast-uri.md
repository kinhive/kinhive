## 2026-10-25 — fix(deps): security bumps zod 4.6.7, happy-dom 21.0.4, fast-uri 3.1.9

- Scope: packages/web/package.json, package.json (pnpm.overrides), pnpm-lock.yaml
- Why lightweight: Dependency security updates clearing Dependabot HIGH/medium alerts (Story 19 triage). web zod 4.4.3 -> 4.6.7 (HIGH, memory-exhaustion), happy-dom 20.9.0 -> 21.0.4 (HIGH, dev/test DOM, major bump), fast-uri -> 3.1.9 via pnpm override (medium/low, transitive). No code changes.
- Risk check: `pnpm --filter @kinhive/web test:unit` 147/147 green (happy-dom 21 major verified), `test:integration` 22/22 green. Residual: zod 3.25.76 via bash-language-server stays (no patched 3.x; the fix 4.6.6 is v4-only and bash-lsp pins zod@3 — a dev/LSP tool, low practical risk). The direct web zod is otherwise unused (removal candidate for Story 61).
