# GGQPA-026 — [Analysis] Re-share window reset on `TicketReIssued`

<!-- prettier-ignore -->
Date: 2026-10-30
Story: [User Story 87](../../requirements/%5BUser-story-87%5Dreissued-entitlement-expiry-projection.md)

## Decision

The owner picked Variant B (window payload on `TicketReIssued`) on [PR #94](https://github.com/baterja/kinhive/pull/94) on 2026-10-30. The full design comparison of both variants lives on the story card (§ Design Comparison) and is not repeated here.

## Mechanism

- The event log is the only source of truth: `materialize_ticket_projection` replays `TicketIssued` + `EntitlementCreated` per read and derives every entitlement's expiry, creation anchor and Cedar policy from the ticket record built at `Issued` time.
- Nothing refreshed that record on re-issue, so a re-share after a passed redemption deadline created entitlements that projected with the lapsed window: `status: expired`, claim denied with `ticket unavailable` — while the write path had already handed out the fresh deadline.
- `ReIssued` now carries `window { created_at, expires_at, constraints }` and the projection resets the ticket record from it; entitlements created after the re-share derive their window from the reset record, exactly as on first issuance. Write path and replay compute the same values.

## Compatibility

- Events without `window` (everything written before this change) replay unchanged: the original ticket window is kept.
- Serialization of `ReIssued` gains one optional field; older readers ignore it.

## Accepted consequence

The ticket `created_at` anchor moves to the re-share time: Cedar `ExpiresAfter` re-anchors and creation-time list ordering moves to the re-share (Variant B trade-off, spelled out on the card).
