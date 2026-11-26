## 2026-11-26 — test(deploy): bind the web healthcheck probe to the base-agnostic path

- Scope: `packages/web/src/deployment-topology.test.mts`, `specs/deployment-security.md` (CONTAINER-002), this entry.
- Why lightweight: a bound test and the spec sentence it cites kept naming the distroless `/nodejs/bin/node` after `822bf516` (#557, PR #588) changed both production probes to `${KINHIVE_WEB_PROBE:-/proc/1/exe}`; `pnpm --filter @kinhive/web test:unit` was red on `main` and took the whole `pnpm test:ci` gate with it. Test-only correction plus the spec text — no production code, API, schema or wire change.
- Risk check: the assertion is exact rather than relaxed, so a fixed base path turns it red (verified by injecting `/nodejs/bin/node` and `/usr/local/bin/node` into the compose probe and reading the failure), while the `/api/nodeInfo` body check and the "no bare `node` argument" check stay. The invariant index copies CONTAINER-002's first sentence, which is unchanged, so `specs/invariants.md` needs no regeneration.
- Follow-up: none.
