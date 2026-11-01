## 2026-10-24 — docs(spdd): reconcile Story 68 with the shipped control-plane auth

- Scope: requirements/[User-story-68]control-plane-authentication-and-network-defaults.md
- Why lightweight: Docs-only reconciliation closing the full-SPDD flow for Story 68 — ticks the acceptance criteria that shipped, records the verification results and sets `State: Implemented`. No code changes.
- Risk check: Story metadata only; the implementation and its tests landed in the preceding full-SPDD commit and every gate was re-run against that exact tree (backend 369/369, web 130 unit + 5 integration, Playwright `test_search_ui.spec.ts` 14/14, fmt/clippy/openapi/spec-links green).
- Follow-up: none.
