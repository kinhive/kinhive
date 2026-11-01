## 2026-10-31 — test(e2e): ui-smoke finding-10 layout assertion measures the settled layout (Story 110)

- Scope: packages/web/e2e/ui-smoke.spec.mts (finding-10 mobile test: atomic two-rect sample, settle poll, DOM-order checks), requirements/[User-story-110]ui-smoke-finding-10-layout-settle-race.md, requirements/README.md (regenerated), spdd/review/lightweight-waiver.md (this entry).
- Why lightweight: Test-only determinism fix with a measured root cause — the assertion compared bounding boxes from two reads that could straddle a render of the still-settling shares list; no product code, API, schema or policy change.
- Risk check: RED measured on the deployed edge before the fix (`Expected: >= 369 / Received: 349`, the filed live signature); the fixed test green 3 consecutive runs per host on the two-host edge with real state; local ui-smoke suite green unthrottled and with `UI_BUNDLE_DELAY_MS=3000` (45 passed each); prettier/eslint, web unit 229/229, web integration 28/28 and `pnpm test:e2e:quick` (14 passed) green.
- Follow-up: none — closes user story 110 when the PR merges.
