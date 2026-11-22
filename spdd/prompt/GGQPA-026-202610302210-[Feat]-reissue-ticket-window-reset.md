# GGQPA-026 — [Feat] Re-share window reset on `TicketReIssued`

<!-- prettier-ignore -->
Date: 2026-10-30
State: implemented
Story: [User Story 87](../../requirements/%5BUser-story-87%5Dreissued-entitlement-expiry-projection.md)
Analysis: [GGQPA-026 analysis](../analysis/GGQPA-026-202610302210-%5BAnalysis%5D-reissue-ticket-window-reset.md)

## R — Requirements

Re-sharing a ticket whose redemption deadline has passed produces invitations that carry a fresh redemption window and are claimable; the window survives a projection rebuild, and entitlements of the original expiry stay expired.

## E — Entities

`TicketEvent::ReIssued { additional_entitlements, window }`, `TicketWindow { created_at, expires_at, constraints }`, `StoredIssuedTicket`, `StoredEntitlement`.

## A — Approach

Variant B (owner's pick): the re-share window rides on `ReIssued`; `materialize_ticket_projection` resets the ticket record from it and each later `EntitlementCreated` derives its window from the reset record. `window: Option` with `#[serde(default)]` keeps old logs replaying unchanged.

## S — Structure

- `packages/backend/src/domain/ticket_reducer.rs` — `TicketWindow`, `window` field.
- `packages/backend/src/services/share_service.rs` — emit the window on re-issue.
- `packages/backend/src/store/projection_cache.rs` — reset the ticket record from the window.
- `specs/ticket-lifecycle.md` — § Re-Issue State Transitions.

## O — Operations

1. RED: `claim_security::reissued_invite_after_deadline_passes_is_claimable`, `claim_security::reissue_window_survives_projection_rebuild` fail on the stale window.
2. GREEN: window on the event + projection reset.
3. Gate: fmt, clippy `--tests -D warnings`, `pnpm test:backend` twice.

## N — Norms

The re-share window replaces the ticket window wholesale (created_at anchor, expiry, constraints); per-entitlement windows within one batch are out of scope (that is Variant A's layer, if ever needed).

## S — Safeguards

Events without `window` replay unchanged, so no migration of existing logs is needed; entitlements created before the re-share keep their original window and expiry semantics.
