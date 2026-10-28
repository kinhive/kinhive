# User Story 87: Re-issued entitlements inherit the original expiry and cannot be claimed

## Status

State: Defined
Readiness: Ready to take — measured live 2026-10-28 during the Story 13 close-out gates; fix directions in Design (per-entitlement expiry in events, or reset the ticket deadline on re-issue).

## Story

As an owner re-sharing a ticket whose redemption deadline has passed, I want the new invitations to
carry a fresh redemption window, so that re-sharing actually extends the invitation instead of
issuing entitlements that are dead on arrival.

## Problem

Measured live on the two-host deployment (2026-10-28):

- `EntitlementCreated` events carry only `{entitlement_id, max_uses}`; the projection rebuilds each
  entitlement's expiry, created_at and Cedar constraints from the ticket's ORIGINAL `Issued` event,
  and nothing refreshes the ticket's `expiresAt` on re-issue.
- A ticket issued with a 15 s redemption deadline flips `pending` → `expired` at its deadline.
  `POST /api/invites/create` on that expired ticket answers 200 with a fresh entitlement id, but the
  entitlement lists `status=expired` and redeeming the invite is denied live (HTTP 403
  `entitlement claim denied … ticket unavailable`).
- Re-shares after a full claim with NO redemption deadline work end to end (invite redeemed, peer
  synced) — the bug is specific to the expiry projection.

Impact: the "re-share an expired ticket to extend invitations" flow (Story 13, AC2) produces
invitations that cannot be redeemed.

## Design

Either persist per-entitlement expiry/constraints in the events, or reset the ticket deadline on
`TicketReIssued`. Rebuild-safety matters: the projection is reconstructed from the event log, so the
new expiry must survive a projection rebuild.

## Acceptance Criteria

- [ ] Given an expired ticket, When the owner re-shares it, Then the new entitlement carries a fresh redemption deadline and its invite is claimable.
- [ ] Given a re-issued entitlement, When redeemed within its window, Then the claim succeeds and the peer syncs.
- [ ] Given the event log of a re-share, When the projection is rebuilt, Then the new entitlement's expiry survives the rebuild.
- [ ] Existing behavior preserved: entitlements of the original expiry stay expired and unclaimable.
