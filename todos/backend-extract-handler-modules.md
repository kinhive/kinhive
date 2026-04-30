# Extract Handler Modules from lib.rs

## Context
- `lib.rs` is 2,226 lines — ~25% of all backend code in a single file.
- It contains AppState, all 17 HTTP handlers, API request/response types, OpenAPI schema, app bootstrap, the full sync orchestration loop, and doc-reading helpers.
- Handler extraction is a proven pattern: `peer_api.rs` and `activity.rs` were already carved out successfully.
- After extraction, `lib.rs` would shrink to ~800 lines (AppState, factory, routing table, sync internals).

## Phase 1: API types extraction
- [ ] Create `api_types.rs` with all `*Response`, `*Input`, `*Record` structs and their `From` impls (~160 lines)
- [ ] Update imports in `lib.rs` and existing handler modules

## Phase 2: Ticket/entitlement handlers
- [ ] Create `handlers/tickets.rs` with `issued_tickets_list`, `joined_tickets_list`, `ticket_revoke`, `ticket_update_constraints`, `next_ticket_id` (~300 lines)
- [ ] Create `handlers/entitlements.rs` with `entitlement_revoke`, `entitlements_list` (~150 lines)
- [ ] Create `handlers/mod.rs` re-exporting submodules

## Phase 3: Share handlers
- [ ] Create `handlers/shares.rs` with `shares_list`, `share_create`, `share_ticket`, `share_join`, `share_remove`, `share_sync_progress`, `validate_path` (~850 lines)
- [ ] Move share-related input/output types alongside handlers

## Phase 4: Meta/utility handlers
- [ ] Create `handlers/meta.rs` with `openapi_json`, `node_info`, `mounts_list`, `load_mounts` (~100 lines)
- [ ] Move doc-reading helpers (`read_meta`, `read_doc_string_key`, `fetch_meta_sizes`) to a `doc_helpers.rs` module

## Phase 5: Cleanup
- [ ] Verify `lib.rs` is reduced to AppState, factory functions, routing table, and sync internals
- [ ] All existing tests pass without modification
- [ ] Run `cargo clippy -- -D warnings` clean

## Acceptance Criteria
- [ ] `lib.rs` is under 900 lines
- [ ] All 20 API endpoints still work (integration tests pass)
- [ ] No public API changes
- [ ] `cargo fmt` and `cargo clippy` clean
