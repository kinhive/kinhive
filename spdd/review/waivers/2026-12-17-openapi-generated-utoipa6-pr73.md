## 2026-12-17 — fix(openapi): regenerate generated OpenAPI artifacts for utoipa 6

- Scope: packages/web/src/client/generated/openapi.json, openapi.d.ts, openapi.zod.mts
- Why lightweight: mechanical regeneration after the utoipa 6 bump merged from main (#62); utoipa 6 emits the nullable `oneOf` branch second, so the committed artifacts drifted from the exporter output
- Risk check: generated files only, produced by `pnpm generate:openapi` in a fresh worktree; no hand edits, no behavior change
- Follow-up: none
