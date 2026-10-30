# User Story 107: Ticket Lifecycle Matrix and Spec-Link Integrity

## Status

State: Defined
Readiness: Ready. Found by the Night 3 conformance audit (F-02, F-06, F-07, F-11). Comment/spec-only plus one test and one checker extension; the `.rs` edits fire the lefthook build, so use the light-release env.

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

- [ ] `pnpm check:spec-links` passes on master.
- [ ] The checker fails on an unresolvable § heading (proven by a fixture or a temporary edit).
- [ ] The ticket lifecycle matrix with a restart column exists; every cell is bound or marked `UNBOUND`.
- [ ] The unknown-constraint rejection is tested.
