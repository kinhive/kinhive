# User Story 107: Ticket Lifecycle Matrix and Spec-Link Integrity

## Status

State: Implemented
Readiness: All four criteria implemented and measured (evidence per criterion below); closes to Done when the story's PR merges. The `[AUTH-014]` citations ship here byte-identically to Story 106's PR (the two changes merge cleanly in either order). UNBOUND matrix cells are the audit findings for the next conformance pass.

## Story

As the owner, I want the ticket state machine written as a state × event matrix with a restart column, and every `/// Spec:` link to resolve, so that spec↔test traceability cannot look green while pointing nowhere.

## Problem

- `check:spec-links` is red on master: the AUTH-014 tests (`tests/api_authorization.rs`, `tests/join_pipeline_tests.rs`) do not cite `[AUTH-014]`.
- 30+ tests cite non-existent headings: `§ "Ticket State Machine"`, `§ "Change Detection"`, `§ "Read-Only Sync"`, `§ "Multi-Source Download"`, `§ "Peer Grants"`, `§ "Self-Join Rejection"`. `check-spec-links.sh` checks that a `Spec:` line exists, not that its heading resolves.
- `specs/ticket-lifecycle.md` has a status table but no lifecycle matrix (issue, claim, re-issue, revoke, constraint update, expiry, Space removal × restart), and `specs/conformance-audit.md` step 2 already points at one.
- No test proves that an unknown constraint `type` is rejected (the corrected spec contract).

## Design

1. Add `[AUTH-014]` to the three test `Spec:` lines.
2. Add § Ticket State Machine to `specs/ticket-lifecycle.md`: rows = Pending/Claimed/ReIssued/Revoked/Expired, columns = claim, re-issue, revoke, constraint update, expiry sweep, Space removal, restart; every cell names its test (or `UNBOUND`).
3. Retarget or create the other dead headings (prefer retargeting to existing headings).
4. Extend `scripts/check-spec-links.sh` so that every `specs/<f>.md § "<h>"` must match a `## § <h>` / `### <h>` heading in that file.
5. Add a unit test: deserializing `{"type":"bogus"}` as `TicketConstraint` fails.

## Acceptance Criteria

- [x] `pnpm check:spec-links` passes (measured on this change: section references on the living surface all resolve, 68/68 spec IDs cited).
- [x] The checker fails on an unresolvable § heading — proven by `scripts/check-spec-links.sh --self-test`, which feeds a fixture with a resolvable ref, `§ "Ghost Heading"` and a wrapped reference and reports exactly the two bad ones.
- [x] The ticket lifecycle matrix with a restart column exists (`specs/ticket-lifecycle.md` § "Ticket State Machine": rows Pending/Claimed/ReIssued/Revoked/Expired × claim, re-issue, revoke, constraint update, expiry sweep, Space removal, restart); every cell names its test or reads `UNBOUND`.
- [x] The unknown-constraint rejection is tested — `domain::ticket_policy::tests::unknown_constraint_type_is_rejected_at_deserialization` (bound to **TLC-003** in § "Ticket Constraint System").
