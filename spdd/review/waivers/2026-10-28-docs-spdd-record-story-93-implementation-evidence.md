## 2026-10-28 — docs(spdd): record story 93 implementation evidence

- Scope: requirements/[User-story-93]expiry-sweep-recascades-terminal-entitlements.md (State: Implemented, per-criterion evidence in the acceptance criteria and Readiness, implementation note in Design), requirements/README.md (regenerated).
- Why lightweight: docs-only story-card reconciliation after the fix landed; no source, test, or behavior change.
- Risk check: evidence names the tests that verify each criterion (`expiry_cascade_runs_once_per_entitlement`, `claimed_entitlement_past_access_window_cascades_once`, `expiry_terminal_marker_survives_projection_rebuild`); AC3 is explicitly left open pending the live run rather than ticked on local evidence.
- Follow-up: close story 93 to Done after the deployed activity stream is observed quiet for an hour.
