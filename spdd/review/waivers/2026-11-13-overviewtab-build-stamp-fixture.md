## 2026-11-13 — fix(web): carry the build stamp in the OverviewTab node fixture

- Scope: `packages/web/src/client/components/__tests__/OverviewTab.test.mts` (the `mockNodeInfo` fixture gains `build: { version, commit }`).
- Why lightweight: test-only fixture repair for a type regression — `NodeInfoResponse` gained a required `build` field with the diagnostics build stamp (#437, PR #468), and the OverviewTab fixture was the one `satisfies NodeInfo` literal left without it. No runtime, API or specification behaviour changes.
- Risk check: `pnpm --filter @kinhive/web exec tsrx-tsc --noEmit` exits 0 (was 16 × TS1360/TS2741 on `OverviewTab.test.mts`), `pnpm --filter @kinhive/web exec vitest run src/client/components/__tests__/OverviewTab.test.mts` passes 20/20. The fixture value matches the `dev` sentinel the backend reports for a build compiled without `KINHIVE_BUILD_SHA`.
- Follow-up: none — the other fixtures (`AppHeader.test.mts`, `api-response-validation.test.mts`, `homeSummaryStore.test.mts`) already carry `build`.
