# Extract Handler Modules from lib.rs

## Context
- `lib.rs` was 2,226 lines — ~25% of all backend code in a single file.
- It contained AppState, all 17 HTTP handlers, API request/response types, OpenAPI schema, app bootstrap, the full sync orchestration loop, and doc-reading helpers.
- Handler extraction is a proven pattern: `peer_api.rs` and `activity.rs` were already carved out successfully.
- After extraction, `lib.rs` shrunk to 437 lines (AppState, factory, routing table, run, next_ticket_id helper).

## Phase 1: API types extraction
- [x] Created `api_types.rs` with all `*Response`, `*Input`, `*Record` structs and their `From` impls (278 lines)
- [x] Updated imports in `lib.rs` and handler modules

## Phase 2: Ticket/entitlement handlers
- [x] Created `handlers/tickets.rs` with `issued_tickets_list`, `joined_tickets_list`, `ticket_revoke`, `ticket_update_constraints` (152 lines)
- [x] Created `handlers/entitlements.rs` with `entitlement_revoke`, `entitlements_list` (72 lines)
- [x] Created `handlers/mod.rs` re-exporting submodules

## Phase 3: Share handlers
- [x] Created `handlers/shares.rs` with `shares_list`, `share_create`, `share_ticket`, `share_join`, `share_remove`, `share_sync_progress`, `validate_path`, plus sync helpers and doc-reading functions (1154 lines)

## Phase 4: Meta/utility handlers
- [x] Created `handlers/meta.rs` with `openapi_json`, `openapi_json_value`, `openapi_json_pretty`, `node_info`, `mounts_list`, `load_mounts` (91 lines)
- [x] Doc-reading helpers (`read_meta`, `read_doc_string_key`, `fetch_meta_sizes`) kept in `handlers/shares.rs` alongside share handlers that use them

## Phase 5: Cleanup
- [x] `lib.rs` reduced to 437 lines: module declarations, AppState, factory functions, routing table, run, next_ticket_id
- [x] All existing tests pass without modification
- [x] `cargo clippy -- -D warnings` clean
- [x] `cargo fmt --all --check` clean

## Acceptance Criteria
- [x] `lib.rs` is under 900 lines (437 lines)
- [x] All API endpoints still work (tests pass)
- [x] No public API changes
- [x] `cargo fmt` and `cargo clippy` clean
