# Decompose share_join into a Testable Pipeline

## Context
- `share_join` is a 360-line monolithic handler interleaving 7 distinct phases: ticket lookup, Cedar policy eval, entitlement validation, iroh import + sync, peer trust setup, ticket consumption, and entitlement claiming.
- It has zero unit test coverage — only exercised through integration tests.
- Its monolithic structure makes it impossible to test individual authorization phases in isolation.
- Edge cases in Cedar evaluation and entitlement binding are expensive to reproduce in integration.

## Phase 1: Extract pure validation steps
- [ ] Extract `validate_ticket_policy(state, ticket_str) -> Result<...>` — ticket lookup + Cedar eval
- [ ] Extract `validate_entitlement(state, ent_id, consumed_ticket) -> Result<...>` — entitlement status gate + grantee binding + Cedar eval
- [ ] Add unit tests for each validation function with mock ticket/entitlement data

## Phase 2: Extract side-effecting steps
- [ ] Extract `import_and_sync(state, ticket_str) -> Result<(Doc, peers)>` — iroh import + sync start
- [ ] Extract `setup_root_path(state, doc, capability, input_path) -> Result<String>` — path validation + watcher/read-sync start
- [ ] Extract `consume_ticket(state, ticket) -> Result<()>` — bind consumer, increment use count, status transition
- [ ] Extract `finalize_join(state, doc, ticket_id, root_path) -> Result<Share>` — entitlement claiming, joined ticket recording, activity event

## Phase 3: Reassemble and test
- [ ] Rewrite `share_join` as a sequential pipeline calling the extracted functions
- [ ] Verify behavioral equivalence via existing integration tests
- [ ] Add targeted unit tests for edge cases: expired tickets, already-claimed entitlements, Cedar deny, import timeout

## Acceptance Criteria
- [ ] `share_join` handler is under 60 lines (pipeline orchestration only)
- [ ] Each extracted step has at least one unit test
- [ ] All existing integration tests pass
- [ ] No public API changes
