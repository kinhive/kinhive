## 2026-11-18 — test(backend): add unit tests for access cache, blob reclaim, and admin handlers

- Scope: `packages/backend/src/services/share_service/access.rs`, `packages/backend/src/services/blob_reclaim.rs`, `packages/backend/src/handlers/admin.rs` — add inline `#[cfg(test)]` unit tests covering authorization cache TTL/fail-open behavior, `BlobReclaim::plan` and capture/stage edge cases, and `/api/admin/compact` + `/api/admin/prune-invites` HTTP handler behavior with zero production behavior changes.
- Why lightweight: pure unit-test coverage addition with no changes to production code, HTTP contracts, database schemas, or specifications (`Behavior-Changed: no`).
- Risk check: zero runtime risk — all new code lives strictly inside `#[cfg(test)] mod tests` and exercises existing functions against isolated temporary directories and disabled-relay loopback endpoints.
- Follow-up: none.
