# GGQPA-025 — [Analysis] Cross-ticket entitlement rejection depends on the ticket lookup path

## Status

- Date: 2026-10-29
- Story: [User Story 101](../../requirements/%5BUser-story-101%5Dcross-ticket-entitlement-rejection-deterministic.md)

## Observation

`share_join_rejects_entitlement_from_different_ticket` returned `400` instead of `403` in about one of ten full backend suite runs; it never fails standalone.

## Lookup paths in `validate_local_ticket`

```mermaid
flowchart TD
  R[redeem_invite: rebuild DocTicket string from invite] --> S{stored ticket with equal string?}
  S -- yes --> B[record = invite's ticket B]
  S -- no --> E[record = ticket of the invite's entitlement A]
  B --> C1{entitlement.ticket == record?}
  E --> C2{entitlement.ticket == record? always true}
  C1 -- no --> F[403 entitlement does not belong to this ticket]
  C2 --> SJ[400 self-join / continue join]
```

| Path      | When                                        | Record   | Cross-ticket check | Outcome (test) |
| --------- | ------------------------------------------- | -------- | ------------------ | -------------- |
| by-string | issuance and invite address snapshots match | ticket B | effective          | 403            |
| fallback  | snapshots differ (address set changed)      | ticket A | vacuous            | 400 self-join  |

## Mechanism

- `share_service::issue_ticket` serializes the ticket via `doc.share(.., RelayAndAddresses)`, embedding the endpoint address at that instant.
- `invite_service::create_invite` takes a second `state.endpoint.addr()` snapshot for the invite's source node. Under parallel load the relay URL or direct address set can change in between; the joiner's rebuilt string then differs from the stored one.
- Proven deterministically by appending a direct address to the invite: the swap then returns `400 {"error":"cannot join your own share (self-join)"}` on master.

## Hypothesis check

The card's hypothesis holds: the 400 is the self-join rejection reached via the fallback path. Projection staleness is not involved — the string comparison itself misses.

## Options

| Option                                                         | Deterministic | Keeps address-drift tolerance | Change size |
| -------------------------------------------------------------- | ------------- | ----------------------------- | ----------- |
| A. Compare the resolved record's `share_id` to invite space_id | yes           | yes                           | small       |
| B. Drop the fallback                                           | yes           | no (legit invites break)      | small       |
| C. Match tickets by namespace instead of full string           | yes           | yes                           | larger      |

Choice: A. Within one space a swapped entitlement is equivalent to presenting that entitlement's own invite, so the space is the identity that matters.

## Open Questions

None — resolved by the choice above.
