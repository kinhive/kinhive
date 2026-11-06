## 2026-11-06 — fix(e2e): read the two peer web ports from the environment

- Scope: `tests/e2e/test_search_ui.helpers.ts` (`E2E_WEB_PORT`, `E2E_PEER_WEB_PORT`,
  `readPort`), `tests/e2e/test_search_ui.spec.ts` (peer configs, readiness probe, direct
  peer-2 URLs), `playwright.config.ts` (`baseURL`), `docs/07-testing-strategy.md` (port
  isolation section).
- Why lightweight: test-harness configuration only — no product behaviour, API, schema,
  event or wire change. The suite keeps its defaults (3001/3002) and gains an escape hatch
  for a host where those ports are already taken.
- Risk check: the only behavioural difference is which two TCP ports the harness binds, and
  only when the env vars are set; with them unset the suite runs exactly the ports it ran
  before. Measured on this host: default run 14/14 passed; with unrelated `http.server`
  listeners holding 3001 and 3002, the unmodified invocation reproduces the reported failure
  (`EADDRINUSE 127.0.0.1:3001`, `1 failed / 13 did not run`) while
  `E2E_WEB_PORT=3101 E2E_PEER_WEB_PORT=3102` passes 14/14 with those listeners still up.
- Follow-up: none. The backend stats ports (46816/46817) and the compose specs keep their
  fixed values; `E2E_WEB_PORT` must stay equal to the peer-1 `WEB_PORT` Playwright's
  `baseURL` uses, which one variable now covers.
