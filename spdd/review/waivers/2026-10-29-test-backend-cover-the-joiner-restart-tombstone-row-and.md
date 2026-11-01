## 2026-10-29 — test(backend): cover the joiner-restart tombstone row and close out Story 85

- Scope: packages/backend/tests/joiner_restart.rs (tombstone assertion after a joiner restart), requirements/[User-story-85]restart-stops-live-sync.md (State -> Done with the measured evidence in Readiness, acceptance criteria ticked), spdd/review/lightweight-waiver.md (this entry).
- Why lightweight: test-coverage extension for behavior already shipped in PR #72 plus docs-only story reconciliation; no production code change.
- Risk check: no source or spec files touched; the restart regression tests run green and the run is recorded in the Readiness line; prettier clean.
- Follow-up: the optional two-host live repro rides the next deploy.
