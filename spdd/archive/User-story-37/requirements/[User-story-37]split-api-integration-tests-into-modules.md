# User Story 37: Split `api.rs` Integration Tests into Logical Modules

## Summary

`packages/backend/tests/api.rs` has grown to 3500+ lines with 68 tests covering disparate concerns. Split it into focused test modules for maintainability, parallel compilation, and discoverability.

## Motivation

- Single-file test suites slow incremental compilation (any change recompiles all 68 tests)
- Hard to find relevant tests when investigating a specific domain
- Merge conflicts when multiple stories touch tests in the same file
- No clear ownership boundary — tests for tickets, entitlements, grants, and invites intermixed

## Proposed Modules

| New File                     | Concern                                                | Est. Tests |
| ---------------------------- | ------------------------------------------------------ | ---------- |
| `tests/api_node_info.rs`     | Node identity and address shape                        | 6          |
| `tests/api_shares.rs`        | Share CRUD, mount listing, watcher gate                | 8          |
| `tests/api_peers.rs`         | Peer list, revoke, share-peers                         | 4          |
| `tests/api_tickets.rs`       | Ticket issuance, revocation, expiry, join validation   | 12         |
| `tests/api_entitlements.rs`  | Entitlement creation, idempotency, revocation, cascade | 8          |
| `tests/api_grants.rs`        | Peer grant updates, share revoke, expiry cascades      | 7          |
| `tests/api_authorization.rs` | Consumer binding, rejoin, read-only enforcement        | 6          |
| `tests/api_invites.rs`       | Invite endpoints (create, list, redeem validation)     | 4          |
| `tests/api_sync.rs`          | Background sync progress reporting                     | 1          |
| `tests/api_share_removal.rs` | Share removal + cascading revocation                   | 6          |
| `tests/api_activity.rs`      | Activity log queries                                   | 1          |
| `tests/api_conflicts.rs`     | Conflict detection                                     | 1          |

Shared helpers (`with_app`, `with_app_state`, `json_body`) move to `tests/common/mod.rs` (already partially exists).

## Acceptance Criteria

- [x] All 71 tests pass after splitting (no behavior change)
- [x] `cargo test --test api_tickets` runs only ticket tests
- [x] Shared helpers importable from `tests/common/`
- [x] `api.rs` file deleted (no residual)
- [x] Compilation time for single-module change is measurably reduced
- [x] Spec annotations preserved on moved tests

## Technical Notes

- Rust integration tests: each file under `tests/` compiles as a separate crate
- Helper module pattern: `tests/common/mod.rs` (convention for shared test code)
- Existing helpers in `tests/common/` (issue_ticket_helper, share_ticket_flow, ticket_string_helper) stay
- Move `with_app`, `with_app_state`, `json_body` into `tests/common/helpers.rs`

## Status

- State: Done
- Readiness: All acceptance criteria met — api.rs deleted, 71 tests across 11 modules, shared helpers in tests/common/

## Dependencies

- None — pure refactoring

## Effort Estimate

Medium (mechanical but large surface area — 3500 lines to split)

## Archive

- archived: 2026-10-28
