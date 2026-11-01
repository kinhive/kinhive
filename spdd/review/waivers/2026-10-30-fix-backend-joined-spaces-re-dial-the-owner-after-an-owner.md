## 2026-10-30 — fix(backend): joined spaces re-dial the owner after an owner restart (Story 103)

- Scope: packages/backend/src/handlers/join_pipeline.rs (neighbor watchdog started at redeem and at startup resume), packages/backend/tests/joiner_restart.rs (owner-restart regression test without joiner action), specs/sync-reconciliation.md (§ Watcher Restoration on Startup), requirements/[User-story-103]owner-restart-stalls-live-sync-on-live-hosts.md (State -> Partial, AC evidence), requirements/README.md (regenerated), spdd/review/lightweight-waiver.md (this entry).
- Why lightweight: Bugfix with a reproduced root cause — the joiner never re-dials a space whose live connection died; the fix is one bounded re-dial loop with no API, schema or policy change.
- Risk check: Regression test failed before the fix with the live signature and passes after; Story 85 restart tests stay green; full backend gate run locally. Node identity untouched.
- Follow-up: live two-host gate (3 of 3 owner-restart cycles) after the next deploy, then Story 103 and Story 85 close out to Done.
