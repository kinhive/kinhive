# User Story 89: Ticket revoke is a silent no-op on a fully-claimed ticket

## Status

State: Implemented
Readiness: Fix in this change set (one commit + PR). TDD: `api_tickets::revoke_claimed_ticket_transitions_to_revoked` was red
before the fix (`left: "claimed"`, `right: "revoked"` on a ticket claimed through `/api/invites/redeem`) and green after.
Gate green locally: fmt, clippy `--tests -- -D warnings`, full backend test suite; `check:spec-ids`/`check:spec-links` report no new findings (the one `AUTH-014` uncited-ID finding is pre-existing on `origin/master` — Story 107's PR #118 adds that citation).
Re-running the original live repro against a deployed host is deploy-gated and happens with the next release.

## Story

As an owner, I want revoking a ticket to work whatever its claim state, so that terminal revocation
is reachable from the API and not only from the event store.

## Problem

Measured live on the two-host deployment (2026-10-28):

- `POST /api/tickets/revoke` cascades and emits `Revoked` only while the ticket is `Pending`; on a
  fully-claimed ticket it is a silent no-op (returns the current state) and the ticket stays
  re-issuable — `Claimed` → `Revoked` is unreachable via the API.
- The unit test reaches terminality by emitting `Revoked` directly into the store, which masks the
  handler guard.
- Observed: revoke of a `Pending` ticket works (status `revoked`, later re-share answers 409);
  revoke of a fully-claimed ticket leaves status `claimed`.

## Design

- The handler gate is the whole defect: `ticket_revoke` ran its cascade under
  `ticket.status == TicketStatus::Pending`, so a `Claimed` ticket skipped the cascade and the
  endpoint answered with its current state. The gate is now `Pending | Claimed`, and both states
  take the same cascade — no second copy of the revocation logic.
- The cascade itself is unchanged and stays centralized in the handler: `TicketEvent::Revoked`,
  `PeerEvent::GrantRevoked` per affected grant, a node-local read-sync stop per affected share, and
  `PeerEvent::WhitelistRevoked` for peers left without grants. The reducer already models
  `Claimed → Revoked` with the entitlement cascade (`TicketEffect::CascadeRevokeEntitlements`), and
  the projection derives the terminal status of the ticket's pending entitlements.
- `Expired` and `Revoked` tickets keep answering with their current state: the reducer rejects
  `Expired × Revoked` as an `InvalidTransition`, so widening the gate further would turn that call
  into a 500 instead of a status read.
- Re-share terminality needs no handler change — `share_service` already answers `409` whenever the
  projected ticket is `Revoked` — but it had no handler-level proof: the `409` test emitted the
  `Revoked` event into the store instead of calling the endpoint. It now revokes through
  `POST /api/tickets/revoke`.

## Acceptance Criteria

- [x] Given a fully-claimed ticket, When the owner revokes it, Then the ticket transitions to revoked and the remaining entitlements stop syncing. — `api_tickets::revoke_claimed_ticket_transitions_to_revoked` claims the single-use ticket through `/api/invites/redeem` on a second node, revokes through the API, and asserts status `revoked`, an unclaimed entitlement of the same ticket projecting `revoked`, and the claimer's grant removed.
- [x] Given a revoked ticket from any prior state, When the owner re-shares it, Then the API answers 409 (terminal). — `api_tickets::revoke_claimed_ticket_transitions_to_revoked` (claimed prior state) and `api_tickets::share_ticket_returns_conflict_for_revoked_ticket` (pending prior state).
- [x] A regression test asserts the handler-level transition for both Pending and Claimed tickets. — `api_tickets::revoke_ticket_marks_ticket_revoked` (pending) and `api_tickets::revoke_claimed_ticket_transitions_to_revoked` (claimed); neither emits the `Revoked` event directly.
