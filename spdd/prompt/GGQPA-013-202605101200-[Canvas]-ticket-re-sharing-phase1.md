# REASONS Canvas — Story 13 Phase 1: Ticket Re-Sharing Backend

| Field      | Value                                                                                     |
| ---------- | ----------------------------------------------------------------------------------------- |
| Canvas ID  | GGQPA-013-202605101200-[Canvas]-ticket-re-sharing-phase1                                  |
| Story      | `requirements/[User-story-13]ticket-re-sharing-with-entitlement-isolation.md` Phase 1     |
| Status     | Implemented                                                                               |
| Norms      | `spdd/template/backend-norms.md`                                                          |
| Safeguards | `spdd/template/global-safeguards.md`                                                      |
| Analysis   | `spdd/analysis/GGQPA-XXX-202605041000-[Analysis]-ticket-re-sharing-without-revocation.md` |

---

## R — Requirement

When a ticket is fully claimed or expired, allow the owner to issue new entitlements on the same ticket without revoking existing peers' access.

1. `POST /api/shareTicket` on a `Claimed` ticket → emit `ReIssued` + `EntitlementCreated` events → return 200 with new entitlements
2. `POST /api/shareTicket` on an `Expired` ticket → same re-issue flow
3. `Revoked` tickets remain terminal → return 409

---

## E — Existing Context

- `TicketEvent::ReIssued { additional_entitlements }` variant already existed in `ticket_reducer.rs`
- `TicketReducer` already had transitions for `Pending → ReIssued` and `Claimed → ReIssued`
- `Expired → ReIssued` transition existed but with hardcoded `entitlement_count: 0`
- `issue_ticket()` returned 409 Conflict for all non-Pending states

---

## A — Approach

### Service-Level Change

Modified `issue_ticket()` to handle three branches:

1. **Pending** → return existing ticket (unchanged behavior)
2. **Claimed/Expired** → create new entitlements, emit `ReIssued` + `EntitlementCreated` events, return 200
3. **Revoked** → return 409 (unchanged, terminal state)

### Reducer Fix

Fixed `Expired → ReIssued` transition to use `additional_entitlements` from the event instead of hardcoding `entitlement_count: 0`.

### Test Updates

- Updated `share_ticket_returns_conflict_for_claimed_ticket` → now expects 200 with re-issued entitlements
- Updated `re_issued_from_expired_reactivates` → expects correct `entitlement_count`
- Added `share_ticket_reissues_expired_ticket` integration test

---

## S — Spec Pointers

- `specs/ticket-lifecycle.md` § "Ticket Determinism and Conflict Handling" — updated for re-issue
- `specs/ticket-lifecycle.md` § "Re-Issue State Transitions" — new section

---

## O — Out of Scope

- Frontend per-entitlement UI (Phase 3)
- ALPN protocol verification (Phase 2 — expected to work, EntitlementClaimHandler validates per-entitlement)
- Delegated re-sharing (peer re-shares on behalf of owner)
- Per-entitlement constraints (all share same constraint set)

---

## N — Non-Functional

- Zero new external dependencies
- All 268 backend tests pass
- No clippy warnings
- Backward compatible: revoked tickets still return 409

---

## S — Summary of Changes

| File                            | Change                                                              |
| ------------------------------- | ------------------------------------------------------------------- |
| `src/domain/ticket_reducer.rs`  | Fix `Expired → ReIssued` to use event's `additional_entitlements`   |
| `src/services/share_service.rs` | `issue_ticket()`: handle Claimed/Expired states with re-issue flow  |
| `specs/ticket-lifecycle.md`     | Update conflict handling, add re-issue section                      |
| `tests/api.rs`                  | Update claimed-ticket test to expect 200, add expired re-issue test |
| `tests/reducer_tests.rs`        | Fix expired re-issue assertion to match new entitlement_count       |
