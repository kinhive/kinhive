# User Story 51: Service Layer Consolidation for Revocation Logic

## Status

- State: Draft
- Readiness: Analysis complete (GGQPA-007), ready for implementation
- Priority: Medium (maintainability — scattered business logic)
- Origin: Architecture analysis GGQPA-007 § "Revocation logic scattered" and "Handler → Store leaky boundary"

## Story

As a backend developer,
I want all revocation and grant lifecycle logic centralized in service modules,
so that handlers remain thin adapters and business rules are not duplicated.

## Problem

Currently, some handlers build event lists and access the store directly, bypassing the service layer:

1. **`ticket_revoke` handler** — builds revocation events and calls `emit_strict()` directly
2. **`join_pipeline` handler** — accesses `ticket_store` directly for multi-step join flow
3. **`handlers/tickets.rs`** — builds event lists for constraint updates

This violates the handler→service→domain boundary, making it harder to:

- Audit all revocation paths
- Ensure consistent event emission
- Add cross-cutting concerns (logging, authorization checks)

## Design

### Consolidate to Service Layer

| Current Location                                | Target Service            | Function                                            |
| ----------------------------------------------- | ------------------------- | --------------------------------------------------- |
| `handlers/tickets.rs` ticket_revoke             | `ticket_service` (NEW)    | `revoke_ticket(state, ticket_id)`                   |
| `handlers/tickets.rs` ticket_update_constraints | `ticket_service` (NEW)    | `update_constraints(state, ticket_id, constraints)` |
| `join_pipeline.rs` direct store access          | `invite_service` (extend) | Already partially there; complete migration         |

### Implementation

1. Create `src/services/ticket_service.rs` — extract ticket lifecycle business logic
2. Handlers call service functions instead of building events directly
3. `join_pipeline` delegates store access through `invite_service`

## Acceptance Criteria

- [ ] `ticket_service.rs` created with `revoke_ticket()` and `update_constraints()`
- [ ] `ticket_revoke` handler delegates to service
- [ ] `ticket_update_constraints` handler delegates to service
- [ ] `join_pipeline` store access goes through service layer
- [ ] All existing integration tests pass without modification
- [ ] No new functionality — pure refactor

## Risk Assessment

| Risk                            | Severity | Mitigation                                                 |
| ------------------------------- | -------- | ---------------------------------------------------------- |
| Behavior change during refactor | Medium   | Tests catch regressions; no logic changes, only relocation |
| Too many service modules        | Low      | ticket_service is a natural grouping                       |

## Scope Out

- New business rules or authorization checks (add after refactor)
- Handler framework migration (axum handler signatures unchanged)
