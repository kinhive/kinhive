## 2026-10-27 — fix(web): regenerate stale openapi zod schemas

- Scope: packages/web/src/client/generated/openapi.zod.mts
- Why lightweight: mechanical regeneration of generated code via `node scripts/generate-openapi-zod.mjs` (58 schemas). `openapi.json` and `openapi.d.ts` already carried `CompatEntryRecord` and `NameMappingReason`, but the zod module was never regenerated after them, so `tsrx-tsc` failed with 3 type errors and `pnpm build:web` did not pass at all. No behaviour or design change.
- Risk check: `pnpm build:web` green (tsrx-tsc + vite build, 225 modules, `public/dist/main.css` 30.66 kB).
- Follow-up: the drift went unnoticed because GitHub Actions minutes are exhausted; the local CI substitute should run `pnpm build:web` so generated-file drift is still caught.
