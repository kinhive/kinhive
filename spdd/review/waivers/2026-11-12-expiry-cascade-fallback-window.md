## 2026-11-12 — test(backend): cover the fallback sweep in the expiry-cascade wait

- Scope: `packages/backend/tests/api_grants.rs` — the wait in
  `entitlement_expiry_cascades_grants_via_enforcement` now spans
  `config.auth_enforcement_interval + 5 s` instead of a fixed 5 s.
- Why lightweight: a test timing window only. No production code, no assertion
  semantics, no spec change.
- Risk check: the fixture never binds the entitlement, so the row projects as
  `expired` off its link clock and `next_entitlement_expiry` skips it — AUTH-013
  deliberately leaves an unclaimed row to the fallback sweep
  (`specs/authorization.md` § Periodic Authorization Enforcement). The old 5 s
  window was shorter than the 10 s default sweep, so the test only passed when
  the loop happened to recompute its wake schedule inside the link's first
  second. That is why it was green in isolation (2.2 s) and red on
  `main f7d3c3a7` under full-suite contention. The window now derives from the
  configured interval, so it tracks the sweep instead of racing it.
- Follow-up: none.
