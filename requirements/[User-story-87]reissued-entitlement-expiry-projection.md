# User Story 87: Re-issued entitlements inherit the original expiry and cannot be claimed

## Status

State: Done
Readiness: The owner picked Variant B on PR #94 (2026-10-30) and it is implemented in PR #107
(stacked on PR #94) — `ReIssued` carries the re-share window and the projection resets the ticket
window from it. Tests
`claim_security::reissued_invite_after_deadline_passes_is_claimable` and
`claim_security::reissue_window_survives_projection_rebuild` cover the acceptance criteria below.
Live 2026-10-31 on the two-host deployment, both hosts running the same post-#107 backend binary and
no deploy during the gate: a ticket issued with a 15 s redemption deadline read `expired` (ticket
and entitlement) once the deadline passed; redeeming its original invite answered 403 `ticket
unavailable`; re-sharing the same space answered 200 with a NEW entitlement id, the ticket
projection returned to `pending` with a fresh `expiresAt`, and the owner's event log carried
`TicketReIssued` with the window `{created_at: <re-share time>, expires_at: <fresh deadline>,
constraints: [expires_after 3600 s]}` plus `EntitlementCreated` for the new entitlement; the
re-share invite claimed on the joiner (200), the joiner recorded the joined space, the owner listed
one granted peer, and a file added on the owner synced to the joiner in 2.1 s; the pre-re-share
entitlement stayed `expired` after the new claim.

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

## Design Comparison (2026-10-29 — Variant B picked by the owner 2026-10-30)

Neither variant is implemented; the failing repro tests assert only behavior (invite API + projection
after rebuild), so they hold under either design.

### Variant A — per-entitlement window in `EntitlementCreated`

`EntitlementCreated { entitlement_id, max_uses, expires_at?, created_at?, constraints? }`: each
entitlement's expiry, creation anchor and constraints ride on its own event; missing fields fall
back to the ticket's `Issued` values.

### Variant B — reset the ticket window on `TicketReIssued`

`ReIssued { additional_entitlements, window? }` with `window { created_at, expires_at, constraints }`:
the projection resets the ticket's window from the payload, and entitlements created after the
re-share derive their window from the reset ticket, exactly as on first issuance.

| Dimension                                                              | A — per-entitlement fields on `EntitlementCreated`                                                                                                                                                 | B — window payload on `ReIssued`                                                                                                                                                           |
| ---------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Event-schema impact                                                    | 3 optional fields on every `EntitlementCreated` (first issuance and re-issue)                                                                                                                      | 1 optional nested payload on `ReIssued` only                                                                                                                                               |
| Rebuild-safety                                                         | values live in the event, rebuild reproduces them                                                                                                                                                  | window lives in the event, rebuild reproduces it                                                                                                                                           |
| Migration of existing logs                                             | missing fields fall back to the ticket's `Issued` values, replay unchanged                                                                                                                         | absent `window` keeps the original window, replay unchanged                                                                                                                                |
| Blast radius on Story 93 (`EntitlementExpired`, `expiry_cascade_done`) | sweep reads `ent.expires_at`, unchanged; but the ticket-level expiry cascade (`ticket.status == Expired` → pending entitlements) still kills fresh entitlements unless ticket semantics change too | sweep and terminal-marker paths untouched; the fresh window keeps the ticket `Pending`, so no premature cascade; `all_expired` ticket expiry still fires once every entitlement has passed |
| What the variant does not fix alone                                    | the ticket-level deadline gates claims (`ticket unavailable`) and drives the cascade — A needs a companion change (ticket window reset, or entitlement-scoped ticket availability)                 | the ticket `created_at` anchor becomes the re-share time (Cedar `ExpiresAfter` re-anchors; creation-time list ordering moves to the re-share)                                              |
| Entitlement heterogeneity                                              | windows may differ per entitlement within one batch                                                                                                                                                | all entitlements of one re-share share the window (matches today's batch semantics)                                                                                                        |

```mermaid
flowchart TB
    subgraph A[Variant A]
        A1["Issued: ticket window W0"] --> A2["EntitlementCreated e1: own window W0"]
        A3["ReIssued: no window data"] --> A4["EntitlementCreated e2: own window W1"]
        A2 --> A5["Projection: e1=W0, e2=W1, ticket deadline stale"]
    end
    subgraph B[Variant B]
        B1["Issued: ticket window W0"] --> B2["EntitlementCreated e1: derives W0"]
        B3["ReIssued: window W1"] --> B4["EntitlementCreated e2: derives W1"]
        B2 --> B5["Projection: ticket=W1, e1=W0 preserved, e2=W1"]
    end
```

### Recommendation

Owner's pick (2026-10-30, [PR #94](https://github.com/baterja/kinhive/pull/94) comment): **Variant B**, as recommended.

Variant B. The ticket-level deadline gates claims on its own, so the ticket window must be reset no
matter what the entitlement events carry — Variant A alone leaves the measured 403 in place. Deriving
per-entitlement values from the window in force at each creation event keeps one source of truth,
gives rebuild parity for free, and needs no companion semantic change. Pick A only if windows must
ever differ per entitlement within one batch — then layer A's optional fields on top of B (B fixes
the ticket gate, A adds per-entitlement overrides).

## Acceptance Criteria

- [x] Given an expired ticket, When the owner re-shares it, Then the new entitlement carries a fresh redemption deadline and its invite is claimable.
- [x] Given a re-issued entitlement, When redeemed within its window, Then the claim succeeds and the peer syncs.
- [x] Given the event log of a re-share, When the projection is rebuilt, Then the new entitlement's expiry survives the rebuild.
- [x] Existing behavior preserved: entitlements of the original expiry stay expired and unclaimable.
