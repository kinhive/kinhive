# User Story 9: Smart Entitlement Expiry Enforcement

## Status

- State: Done
- Readiness: Complete
- Spec: specs/authorization.md
- Priority: Low
- Depends on: Event-sourcing adoption (completed in Story 12)
- Implemented: Approach A (next-deadline timer with event notification)

## Story

As a backend maintainer, I want entitlement expiry enforcement to be triggered by upcoming deadlines rather than a fixed polling interval, so that expired access is revoked precisely at expiry time without wasting cycles scanning all entitlements every 10 seconds.

## Problem

The current enforcement loop (`start_authorization_enforcement_loop`) runs every 10 seconds unconditionally:

1. **Wasted cycles**: Most ticks find zero expired entitlements — the query scans all `pending`/`claimed` entitlements with `expires_at` on every tick.
2. **Up to 10-second delay**: An entitlement that expires at T+0 won't be enforced until the next tick (worst case T+10).
3. **No priority awareness**: All entitlements are treated equally regardless of how soon they expire.
4. **Scaling concern**: As entitlement volume grows, the periodic full-table scan becomes proportionally more expensive.

## Proposed Approaches

### Approach A: Next-Deadline Timer (Recommended)

Maintain a "next expiry" timer that fires precisely when the earliest entitlement expires:

1. On entitlement creation/update, check if new `expires_at` is earlier than current timer.
2. If so, reset the timer to fire at the new `expires_at`.
3. When the timer fires, run `enforce_authorization_once`, then schedule the next-earliest deadline.
4. Keep a fallback sweep interval (e.g., 5 minutes) as a safety net for clock drift or missed events.

<!-- prettier-ignore -->
**Pros**: Near-zero latency, no wasted ticks, precise revocation.
**Cons**: Requires notifying the enforcement task when entitlements change (channel or watch).

### Approach B: Priority Queue with Batch Drain

Use a `BinaryHeap<(Instant, EntitlementId)>` sorted by `expires_at`:

1. On entitlement creation, push to the heap.
2. Background task peeks at the top, sleeps until that deadline, then drains all due entries.
3. After drain, peeks at new top for next sleep.

<!-- prettier-ignore -->
**Pros**: Efficient batch processing, natural ordering.
**Cons**: Heap must be kept in sync with database state (revocations, manual expiry changes).

### Approach C: Event-Driven (Post Event-Sourcing)

If event sourcing is adopted, entitlement expiry becomes an event-triggered side effect:

1. `EntitlementCreated` event with `expires_at` schedules a delayed `EntitlementExpired` event.
2. The state machine processes `EntitlementExpired` and emits `GrantRevoked` + `SyncStopped` effects.
3. No polling needed — the scheduler is the source of truth.

<!-- prettier-ignore -->
**Pros**: Cleanest architecture, testable, auditable.
**Cons**: Requires event-sourcing infrastructure.

## Acceptance Criteria

- [x] Expired entitlements are enforced within 1 second of their `expires_at` time.
- [x] No periodic full-table scan of entitlements (except safety-net sweep).
- [x] Enforcement task is idle when no entitlements are near expiry.
- [x] Entitlement creation/revocation correctly updates the next-deadline timer.
- [x] Existing cascade behavior (grant removal, sync stop, whitelist cleanup) is preserved.

## Why Deferred

The 10-second polling loop is functionally correct and adequate for current scale. This story becomes valuable when:

- Event-sourcing infrastructure provides a natural scheduling mechanism (Approach C).
- Entitlement volume grows enough that periodic scanning becomes a measurable cost.
- Near-instant expiry enforcement becomes a product requirement (e.g., for paid tiers).

## Related Artifacts

- `packages/backend/src/services/peer_service.rs` — current enforcement loop
- `packages/backend/src/store/entitlement_store.rs` — `expire_due_entitlements_returning_ids`
- `specs/authorization.md` § Periodic Authorization Enforcement
- `spdd/archive/analysis/GGQPA-XXX-202605030940-[Analysis]-event-sourcing-adoption-roadmap.md`

## Archive

- archived: 2026-10-28
- superseded-by: specs/authorization.md
