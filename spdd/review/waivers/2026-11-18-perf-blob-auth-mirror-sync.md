## 2026-11-18 — fix(perf): batch blob authorization and mirror state transactions

- Scope: `packages/backend/src/blob_auth.rs`, `packages/backend/src/services/share_service/mirror_sync.rs`, `packages/backend/src/store/mirror_state/mod.rs`, `packages/backend/tests/blob_auth_security.rs`, `spdd/review/waivers/2026-11-18-perf-blob-auth-mirror-sync.md`
- Why lightweight: Targeted SQLite and authorization performance/contention fixes (single peer-grant projection per `get_many` batch while preserving full-batch hash examination under `AUTH-021`, transactional batching of mirror-state updates and local-extra discovery, and 5s SQLite `busy_timeout`) with no observable API or behavioral contract changes.
- Risk check: Existing authorization invariants (`AUTH-021`, fail-closed store errors, immediate revocation reflection) and mirror sync atomicity/conflict behavior are preserved and verified by unit tests plus integration suites.
- Follow-up: None required.
