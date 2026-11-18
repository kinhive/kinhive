## 2026-11-18 — test(backend): verify atomic SQLite rollback on mid-batch event failure

- Scope: `packages/backend/tests/event_store_rollback_tests.rs`,
  `spdd/review/waivers/2026-11-18-event-batch-rollback-test.md`
- Why lightweight: adds integration test coverage for the existing SQLite
  transaction boundary in `SqliteTicketStore::append_events` and the
  post-commit projection refresh guard in `emit_strict` (Refs #168) without
  modifying any production code, schemas, or observable behavior.
- Risk check: tests run strictly against temporary `SqliteTicketStore` databases
  in `tempfile::tempdir()` using SQLite `BEFORE INSERT ON events` triggers to
  inject mid-batch failures; no shared state or runtime code paths are altered.
- Follow-up: none; production behavior and specifications remain unchanged.
