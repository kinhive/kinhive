# User Story 101: Cross-ticket entitlement rejection is deterministic

## Status

State: Implemented
Readiness: Fix merged in PR #96 (2026-10-29, AUTH-014). Verified live on the two-host deployment at master 2ba746f during the 2026-10-30 night gate (AUTH-014 scenario green). Close-out to Done pending a living-spec link.

## Story

As a share owner, I want a redeemed invite whose entitlement belongs to a different space to be
rejected with the same 403 every time, so that the entitlement-belongs-to-ticket check never
depends on how the local ticket happened to be looked up.

## Problem

`share_join_rejects_entitlement_from_different_ticket` (packages/backend/tests/api_authorization.rs)
failed about once in ten full `pnpm test:backend` runs with `400` instead of `403`.

`redeem_invite` rebuilds a `DocTicket` string from the invite and calls `validate_local_ticket`.
The lookup first matches that string against the stored issued tickets; on a miss it falls back to
resolving the ticket through the invite's entitlement. The rebuilt string only matches when the
endpoint address snapshot taken by `doc.share()` at issuance equals the one `create_invite` takes
a moment later — under load the endpoint's relay/direct address set can change between the two
snapshots, so the string lookup misses.

On the fallback path the record IS the entitlement's own ticket, so the later check
`ent.issued_ticket_id != record.id` is vacuous and an entitlement from another space passes it.
The request then continues to the self-join check and fails with
`400 cannot join your own share (self-join)` — or, for a remote joiner, would continue past the
ticket-binding check altogether. Forcing the fallback (an extra direct address in the invite)
reproduces the 400 deterministically.

## Design

`validate_local_ticket` receives the invite's `space_id` and rejects any resolved record whose
`share_id` differs with `403 entitlement does not belong to this ticket`, before any other
ticket or entitlement check, on both lookup paths. The fallback through the entitlement stays: it
is what lets a legitimate invite redeem when its rebuilt ticket string differs from the stored one.

## Acceptance Criteria

- [x] Given an invite for space B carrying space A's entitlement, When its rebuilt ticket string
      misses the by-string lookup, Then redeem returns 403. (verified:
      `share_join_rejects_entitlement_from_different_space_when_ticket_string_differs`)
- [x] Given the same swap where the string lookup hits, Then redeem returns 403. (verified:
      `share_join_rejects_entitlement_from_different_ticket`)
- [x] Given a ticket resolved through the entitlement for another space, When
      `validate_local_ticket` runs, Then it fails with 403 before status checks. (verified:
      `step1_rejects_entitlement_fallback_for_another_space`)
- [x] A legitimate invite whose rebuilt ticket string differs still resolves via the entitlement.
      (verified: `step1_falls_back_to_entitlement_when_ticket_string_rebuilt`)

## Spec

Spec: specs/authorization.md § "Entitlement Security Properties" (AUTH-014)

## Dependencies

- `spdd/analysis/GGQPA-025-202610291400-[Analysis]-cross-ticket-entitlement-rejection.md`
- `spdd/prompt/GGQPA-025-202610291400-[Fix]-cross-ticket-entitlement-rejection.md`
