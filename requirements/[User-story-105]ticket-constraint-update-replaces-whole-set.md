# User Story 105: Ticket constraint update replaces the whole constraint set

## Status

State: Done
Readiness: Fix shipped in this change set (one commit + PR). TDD: the acceptance tests were red
before the fix — the update kept `[max_uses 1, expires_after 600]` from a `[max_uses 1]` request
and an added time limit gated no claim — and green after. Gate green locally: fmt, clippy
`--tests -- -D warnings`, full backend test suite, `check-spec-ids`/`check-spec-links` clean. The
60 s figure of the second criterion is proven without a 60 s wall-clock wait: the regenerated
policies are evaluated at `created_at + 61 s` (denied) and `created_at + 59 s` (allowed) on the
exact `[expires_after 60]` set, and the end-to-end claim test uses a 2 s limit. Live repro passed
on the two-host deployment (2026-10-31, master `9303380`, deployed with `scripts/hot-patch.sh`):
`[max_uses 3, expires_after 600]` updated with `[max_uses 1]` answered exactly `[max_uses 1]`
with `expiresAt` null (projected set identical); a no-time-limit ticket updated with
`[expires_after 60]` projected `expiresAt = created_at + 60 s`, and a claim at +62 s was denied
(HTTP 403). The live denial is the claim gate's expiry check backed by the re-derived expiry
("ticket unavailable"); the Cedar deny at `created_at + 61 s` for both the ticket and the
claim-gate policy is proven in-process by
`constraint_update_adding_time_limit_regenerates_claim_policy`.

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

- `TicketEvent::ConstraintsUpdated` carries the full new constraint list (`constraints`); the
  reducer replaces the projected set (`max_uses` from the set's `max_uses`, defaulting to 1 as at
  issuance) and emits the Cedar regeneration effect.
- The projection replaces the constraint set and regenerates the Cedar policies from it — the
  ticket's own policy and every entitlement's policy, the latter being the policy that gates
  claims. A stale entitlement policy would leave an added time limit unenforced on the claim path.
- The projected expiry (ticket and entitlements) is re-derived from the set's `expires_after` as
  `created_at + durationSecs` — the same boundary the generated policy enforces — and cleared when
  the set has no `expires_after`. Without this, dropping a time limit would only half-take: the
  Cedar clause disappears while the absolute deadline (what the expiry sweep, the status
  projection and the UI read) survives.
- Event-log compatibility: `ConstraintsUpdated` keeps its `new_max_uses` field and gains
  `constraints` alongside it. Old `ConstraintsUpdated { new_max_uses }` events decode and replay
  as a max-uses-only update (both shapes decode).

## Acceptance Criteria

- [x] Given a pending ticket with `[max_uses 3, expires_after 600]`, When it is updated with
      `[max_uses 1]`, Then the projected set and the response are exactly `[max_uses 1]`. (Live
      repro 2026-10-31: response and projected set exactly `[max_uses 1]`, `expiresAt` null.)
- [x] Given a pending ticket without a time limit, When it is updated with
      `[expires_after 60]`, Then a claim after 60 s is denied by the regenerated policy. (Live
      repro 2026-10-31: `expiresAt` re-derived as `created_at + 60 s`; claim at +62 s denied,
      HTTP 403.)
- [x] Given an event log written before the change, When it replays, Then max-uses-only updates
      project as before.
- [x] The spec statement is bound to a test (`check:spec-links`).
