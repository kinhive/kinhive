# User Story 111: The web UI cannot turn off a claimed link

## Status

State: Implemented
Readiness: Fix in this change set (one commit + PR). TDD: `TicketsTab` "enables revoke for a claimed
invite and keeps it disabled for expired or revoked invites" was red before the change (`claimed`
rendered `disabled: true`) and green after; `pnpm test:frontend` run locally. No deploy — the PR is
the handoff.

## Story

As an owner, I want the "Turn off link" button to stay available while an invite is claimed, so that
I can revoke a link from the web UI in every state the revoke API accepts.

## Problem

`POST /api/tickets/revoke` transitions a fully-claimed ticket to `Revoked` (Story 89), and
`specs/ticket-lifecycle.md § "Ticket Revocation"` states revocation is valid from both `Pending` and
`Claimed`. The web UI still gated the action on the `pending` status alone
(`disabled={ticket.status !== "pending"}` in `TicketsTab.tsrx`), so the owner could only revoke a
claimed link through the API — the product was missing a capability the API and the spec both ship.

## Design

- The disabled condition becomes a status predicate: the button is enabled for `pending` and
  `claimed`, disabled for `expired` and `revoked`.
- `expired` and `revoked` stay disabled because the endpoint answers those states with the ticket's
  current status instead of transitioning it (the reducer rejects `Expired × Revoked`); an enabled
  button there would look like it did nothing.
- No new strings: the label and the status-pill vocabulary are unchanged in both locales. No API,
  schema or policy change — the backend gate and its cascade are untouched.

## Acceptance Criteria

- [x] Given a claimed invite, When the tickets tab renders it, Then the "Turn off link" action is enabled. — `TicketsTab` "enables revoke for a claimed invite and keeps it disabled for expired or revoked invites" asserts the rendered `disabled` flags per status.
- [x] Given an expired or revoked invite, When the tickets tab renders it, Then the "Turn off link" action stays disabled. — same test.
- [x] The existing pending and revoked expectations still hold. — `TicketsTab` "renders revoke buttons for issued tickets".

Spec: specs/ui-components.md § "Tickets Tab"
