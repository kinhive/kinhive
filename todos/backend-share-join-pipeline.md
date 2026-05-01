# Decompose share_join into a Testable Pipeline

## Context
- `share_join` was a 360-line monolithic handler interleaving 7 distinct phases.
- Decomposed into `handlers/join_pipeline.rs` with 8 independently callable steps.
- The handler is now ~50 lines of sequential pipeline calls.

## Phase 1: Extract pure validation steps
- [x] `validate_local_ticket(state, ticket_str)` — ticket lookup + Cedar eval
- [x] `validate_entitlement(state, ent_id, local_ticket)` — entitlement status gate + grantee binding + Cedar eval

## Phase 2: Extract side-effecting steps
- [x] `claim_remote_entitlement(state, ticket, ticket_str, ent_id)` — foreign entitlement claim via ALPN
- [x] `import_and_start_sync(state, ticket)` — iroh import + sync start + peer trust
- [x] `record_peer_grants(state, imported, entitlement)` — grant recording
- [x] `setup_root_path(state, doc_id, capability, input_path)` — path validation + watcher/read-sync
- [x] `consume_local_ticket(state, local_ticket)` — bind consumer, increment use count, status transition

## Phase 3: Reassemble and test
- [x] `share_join` handler rewritten as sequential pipeline (~50 lines)
- [x] `finalize_join(state, ...)` — entitlement claiming, joined ticket recording, activity event
- [x] All existing integration tests pass
- [ ] Add targeted unit tests for edge cases (deferred — requires mock infrastructure)

## Acceptance Criteria
- [x] `share_join` handler is under 60 lines (pipeline orchestration only)
- [x] Each extracted step is an independently callable function
- [ ] Each extracted step has at least one unit test (deferred to backend-separate-business-logic.md)
- [x] All existing integration tests pass
- [x] No public API changes
