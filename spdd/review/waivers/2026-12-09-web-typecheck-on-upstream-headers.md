## 2026-12-09 — fix(web): declare the upstream-headers test seam in WebServerOptions

- Scope: `packages/web/src/server.mts`, `spdd/review/waivers/2026-12-09-web-typecheck-on-upstream-headers.md`
- Why lightweight: root-cause bugfix for the main compile check — `packages/web/src/server.test.mts` has passed `onUpstreamHeaders` to `createWebServer` since 7f43320c, but `WebServerOptions` never declared it, so `tsrx-tsc` failed with TS2353 on main (compile-check run 48191546338). The option is declared and invoked when the upstream response headers arrive; proxy behaviour is unchanged.
- Risk check: additive optional field, no call site passes it outside the test. `pnpm --filter @kinhive/web exec tsrx-tsc --noEmit` exit 0; the bound test `returns 502 on upstream timeout before headers and destroys response on mid-stream timeout` passes.
- Follow-up: none.
