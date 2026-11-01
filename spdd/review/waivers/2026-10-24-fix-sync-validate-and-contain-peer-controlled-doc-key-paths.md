## 2026-10-24 — fix(sync): validate and contain peer-controlled doc-key paths

- Scope: packages/backend/src/sync/safe_path.rs, packages/backend/src/sync/apply.rs, packages/backend/src/sync/mod.rs, packages/backend/src/services/share_service.rs, specs/sync-reconciliation.md
- Why lightweight: Root-cause security bugfix — peer-controlled `file:` doc keys reached `root.join(...)` with no validation. The fix validates and normalizes them at ingestion and again at the two filesystem join points (sync apply, conflict resolution) and adds adversarial tests. No domain model, API contract or protocol change.
- Risk check: Pure input validation and path containment; the only behavior change is that unsafe paths are rejected with error results/conflicts instead of being written. Verified by unit tests for hostile keys, traversal, absolute paths and symlink escapes, plus the pre-commit clippy and unit-test gates.
- Follow-up: none — the contract is recorded in specs/sync-reconciliation.md § "Peer Path Safety".
