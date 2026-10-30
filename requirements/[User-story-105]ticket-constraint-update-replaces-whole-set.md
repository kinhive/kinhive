# User Story 105: Ticket constraint update replaces the whole constraint set

## Status

State: Defined
Readiness: Ready to take. Measured live on master `2ba746f` (2026-10-30): a pending ticket issued with `[max_uses 3, expires_after 600]` was updated via `POST /api/tickets/constraints` with `[max_uses 1]`; the response carried `[max_uses 1, expires_after 600]` — the `expires_after` constraint survived although the request omitted it. Code path: `handlers/tickets.rs::ticket_update_constraints` emits `TicketEvent::ConstraintsUpdated { new_max_uses }` only, so every non-`max_uses` constraint in the request is ignored.

## Story

As a share owner adjusting a pending invite,
I want a constraint update to set exactly the constraints I sent,
so that I can add, change or drop a time limit on an invite before anyone claims it.

## Problem

`specs/ticket-lifecycle.md` § "Ticket Constraint Updates" states the endpoint "replaces the
projected ticket constraint set" and regenerates the Cedar policy. The handler only forwards the
`max_uses` value into the event, so:

- an `expires_after` in the request is ignored (cannot be added or changed);
- an omitted `expires_after` is kept (cannot be dropped);
- the response still reports success with the old temporal constraint.

## Design

- `TicketEvent::ConstraintsUpdated` carries the full new constraint list; the reducer replaces the
  projected set and regenerates the Cedar policy from it.
- Event-log compatibility: old `ConstraintsUpdated { new_max_uses }` events keep replaying as a
  max-uses-only update (decode both shapes).

## Acceptance Criteria

- [ ] Given a pending ticket with `[max_uses 3, expires_after 600]`, When it is updated with
      `[max_uses 1]`, Then the projected set and the response are exactly `[max_uses 1]`.
- [ ] Given a pending ticket without a time limit, When it is updated with
      `[expires_after 60]`, Then a claim after 60 s is denied by the regenerated policy.
- [ ] Given an event log written before the change, When it replays, Then max-uses-only updates
      project as before.
- [ ] The spec statement is bound to a test (`check:spec-links`).
