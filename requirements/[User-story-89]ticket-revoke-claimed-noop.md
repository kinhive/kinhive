# User Story 89: Ticket revoke is a silent no-op on a fully-claimed ticket

## Status

State: Defined
Readiness: Ready to take — measured live 2026-10-28 during the Story 13 close-out gates; fix in the ticket revoke handler.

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

## Acceptance Criteria

- [ ] Given a fully-claimed ticket, When the owner revokes it, Then the ticket transitions to revoked and the remaining entitlements stop syncing.
- [ ] Given a revoked ticket from any prior state, When the owner re-shares it, Then the API answers 409 (terminal).
- [ ] A regression test asserts the handler-level transition for both Pending and Claimed tickets.
