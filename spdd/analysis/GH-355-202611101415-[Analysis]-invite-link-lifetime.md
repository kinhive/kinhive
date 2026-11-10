# Analysis: An unredeemed invite link has no lifetime of its own

## Status

- State: Active
- Readiness: Blocked on owner decisions (see § Open owner decisions). No Canvas until they are answered.
- Source: GH-355

## Business Input

Source: GitHub issue GH-355. Today an invite link and the access it grants share one clock:
the ticket's `expires_at`. "Short-lived invite, long-lived access" (a link valid for 24 h whose
access, once claimed, lasts 7 days) cannot be expressed. The question is whether an unredeemed
link should get its own lifetime, and how.

## Linked Work Items

- GH-355 — this analysis.
- GH-354 / PR #357 — a second invite for the same Space mints a fresh entitlement instead of
  reusing a claimed one. Every option below assumes one entitlement per invite string, which
  #357 establishes.
- `specs/ticket-lifecycle.md`, `specs/authorization.md` § "Entitlement Claim Flow".

## Current behavior (verified on `main`)

| Concept            | Location                                                                                  | Behavior                                                                                                                                                                                                                                        |
| ------------------ | ----------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Invite string      | `packages/backend/src/domain/space_invite.rs:30-71`                                       | `kinhive1_<BASE32(JSON)>` of `{space_id, entitlement_id, source_nodes, edge_capability}`. No timestamp, no signature. The struct has no `deny_unknown_fields`, so an added optional field is ignored by older parsers.                          |
| Ticket events      | `packages/backend/src/domain/ticket_reducer.rs:47-90`                                     | `Issued { created_at, expires_at, constraints, … }`, `EntitlementCreated`, `EntitlementClaimed`, `EntitlementRevoked`, `EntitlementExpired`, `ConstraintsUpdated`, `Revoked`, `Expired`. One `expires_at`, on the ticket.                       |
| Clock derivation   | `packages/backend/src/store/projection_cache.rs:673,690,1198-1206`                        | `expires_at` comes from `ExpiresAfter { durationSecs }` anchored at `created_at`, or from an explicit `expiresAt`; every entitlement copies it (`entitlement.expires_at = ticket.expires_at`).                                                  |
| Pending expiry     | `packages/backend/src/store/projection_cache.rs:756-762`                                  | A pending ticket or entitlement past `expires_at` reads as expired; nothing deletes it.                                                                                                                                                         |
| Claim gate         | `packages/backend/src/protocol/entitlement_claim.rs:147-240`                              | Under a per-ticket lock: reject `Revoked`/`Expired` ticket and entitlement, reject a foreign binding, then evaluate the ticket policy and the entitlement policy (Cedar).                                                                       |
| Cedar clause       | `packages/backend/src/domain/ticket_policy.rs:188-191`                                    | `ExpiresAfter` → `context.currentTimestamp < created_at + durationSecs`. The same clause gates claim and later validity.                                                                                                                        |
| Constraint parsing | `packages/backend/src/domain/ticket_policy.rs:23,723`                                     | Constraints are a tagged enum; an unknown variant fails deserialization (test at :723). A new constraint variant is therefore not readable by an older binary.                                                                                  |
| Sweep              | `packages/backend/src/services/peer_service.rs:274-511`                                   | `expiry_notify` + fallback pass write `EntitlementExpired` and cascade-revoke the grants made through that entitlement.                                                                                                                         |
| Defaults           | `ticket_policy.rs:54-56`; `packages/web/src/client/components/ShareDetails.tsrx:29,65-66` | API default constraints are `MaxUses { max: 1 }` with no time limit, so an API invite without `expiresAt` never expires. The share panel defaults to `useExpiry = true`, now + 1 h — a UI link and the access it grants both die after an hour. |
| API                | `packages/backend/src/api_types.rs:344-387`                                               | `InviteCreateInput { spaceId, expiresAt?, constraints?, edgeCapability? }`; `InviteListItem { entitlementId, status, createdAt, expiresAt? }`. One expiry field in each direction.                                                              |

The consequence: the UI's 1-hour default protects the link and silently caps the access at the
same hour; an API invite without `expiresAt` leaves an unclaimed link valid forever.

## Requirements

- **R1** Revoke or expire an unclaimed link without touching access already granted.
- **R2** Identity of already-joined peers stays stable (no re-binding, no new entitlement for them).
- **R3** The person receiving the link can see how long it is valid before redeeming.
- **R4** Invites already in the wild (no link-TTL field) keep working unchanged.
- **R5** (derived) Enforcement is on the issuer: the claim gate is the only point that can refuse a
  link, because the string is user-held and unsigned.
- **R6** (derived, growth) No new artefact grows without bound.

## Option set

### (a) Embed `expires_at` in the invite string

Add an optional `link_expires_at` to `SpaceInvite`. The redeemer can show it (R3). The issuer
must **not** trust it: the string is unsigned, so anyone can edit the JSON. A real guarantee
still needs the issuer to hold the same deadline (that is option b) or to sign the payload with
its node key (new format version, new verification path, key-rotation story).

### (b) Separate `link_expires_at` on the issued ticket / entitlement

A new field carried by `Issued` (and on the entitlement), checked in the claim gate only:
`claim allowed ⇔ now < link_expires_at` (absent ⇒ no link limit). `expires_at` keeps meaning
"access ends". Once claimed, the link clock is irrelevant. Revoking an unclaimed link =
`EntitlementRevoked` on a pending entitlement, which already exists and touches no grant (R1).
Old events have no field ⇒ `#[serde(default)]` ⇒ unchanged behaviour (R4).

### (c) First-class "share link" entity

A `ShareLink { link_id, ticket_id, entitlement_id?, link_expires_at, status }` with its own
events (`LinkCreated`, `LinkRevoked`, `LinkExpired`, `LinkRedeemed`), many per ticket. Clean
model, list/revoke UI per link, but a new projection, new endpoints, new sweep branch, and new
retention rules for dead links. After #357 a link is already 1:1 with an entitlement, so the
entity largely duplicates the pending entitlement.

### (d) UI-only shorter default

Change the share panel default. It cannot separate the two clocks: any `expires_at` short
enough to protect the link also ends the access. **Not enough** — it fails the core question;
it only moves the trade-off.

### (e) Link TTL as a Cedar constraint variant (`ClaimBefore { durationSecs }`)

Reuses the constraint pipeline and Cedar rendering. But an unknown constraint variant fails
deserialization on older binaries (`ticket_policy.rs:723`), and the Cedar clause would have to
apply only at claim, not at later validity — the policy currently uses one clause for both.
Listed for completeness; it is (b) wearing a constraint's clothes, with a worse back-compat story.

### Comparison

| Criterion                        | (a) embed only | (a)+(b) embed + store | (b) store         | (c) link entity        | (d) UI default | (e) constraint         |
| -------------------------------- | -------------- | --------------------- | ----------------- | ---------------------- | -------------- | ---------------------- |
| Separates link and access clocks | no guarantee   | yes                   | yes               | yes                    | **no**         | yes                    |
| R1 revoke unclaimed only         | no             | yes (existing event)  | yes               | yes                    | no             | yes                    |
| R3 visible to receiver           | yes (offline)  | yes (offline)         | only after a call | only after a call      | no             | only after a call      |
| R4 old invites unchanged         | yes            | yes                   | yes               | yes (no link = legacy) | yes            | **old binaries break** |
| Trust story                      | forgeable      | issuer enforces       | issuer enforces   | issuer enforces        | n/a            | issuer enforces        |
| New events / projections         | 0              | 1 field               | 1 field           | ~4 events + 1 proj.    | 0              | 1 variant              |
| Growth (R6)                      | none           | none                  | none              | dead links need GC     | none           | none                   |
| Rough cost                       | S              | S–M                   | S                 | L                      | XS             | M                      |

```mermaid
flowchart LR
  subgraph Today
    T1[Issued.expires_at] --> E1[entitlement.expires_at]
    E1 --> C1{claim: now < expires_at}
    E1 --> V1{access valid: now < expires_at}
  end
  subgraph Option_b["(b) / (a)+(b)"]
    T2[Issued.link_expires_at] --> C2{claim: now < link_expires_at}
    T3[Issued.expires_at] --> V2{access valid: now < expires_at}
    S[invite string link_expires_at - display only] -.-> UI[receiver sees deadline]
  end
```

```mermaid
stateDiagram-v2
  [*] --> Pending: invite created
  Pending --> Claimed: claim before link_expires_at
  Pending --> LinkExpired: now >= link_expires_at (derived, no grant to revoke)
  Pending --> Revoked: EntitlementRevoked (no grant touched)
  Claimed --> Expired: now >= expires_at (sweep cascades grants)
  Claimed --> Revoked: EntitlementRevoked (cascades grants)
```

`LinkExpired` is derived from the stored deadline, not a stored state (no new event needed).

## Impact map (for the recommended path)

| Area                                | Change                                                                                                                                                     |
| ----------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `TicketEvent::Issued` / entitlement | Optional `link_expires_at`, `#[serde(default)]`; projected into the ticket/entitlement row.                                                                |
| `projection_cache.rs:756-762`       | Pending read-as-expired uses `link_expires_at` when set, `expires_at` otherwise.                                                                           |
| Claim ALPN (`entitlement_claim.rs`) | One check under the existing lock, before the Cedar gates: pending + past `link_expires_at` ⇒ deny `"invite link expired"`.                                |
| Cedar                               | Unchanged. Access validity stays on `ExpiresAfter`/`expires_at`.                                                                                           |
| Sweep (`peer_service.rs`)           | Unchanged: an unclaimed entitlement has no grants to cascade. The earliest-deadline scan (`projection_cache.rs:159-171`) need not wake for link deadlines. |
| `POST /api/invites/create`          | Optional `linkExpiresAt` (or `linkTtlSecs`); validated `≤ expiresAt` when both set. OpenAPI pair + `openapi.zod.mts` regen.                                |
| `GET /api/invites/list`             | `linkExpiresAt` on `InviteListItem`; status reflects link expiry for pending items.                                                                        |
| Invite string (phase 2)             | Optional `link_expires_at` in `SpaceInvite`, display-only; older parsers ignore it.                                                                        |
| Web form + i18n                     | Two controls ("link valid for" / "access valid for"), receiver-side "link valid until" on redeem. New strings in every locale.                             |
| Spec                                | `specs/ticket-lifecycle.md` matrix gains the `link_expires_at` row; new rule id bound to the claim-deny test.                                              |
| Back-compat                         | Absent field = today's behaviour; no data migration (no users yet).                                                                                        |

## Recommendation (phased — pending owner pick)

1. **Phase 1, smallest real guarantee — option (b):** issuer-stored `link_expires_at`, enforced
   in the claim gate, exposed in create/list, two controls in the share panel. Satisfies R1, R2,
   R4, R5, R6.
2. **Phase 2 — (a) as display:** copy the deadline into the invite string so the receiver sees it
   offline (R3). Display-only; the issuer remains authoritative, so no signature is needed.
3. **Not now — (c):** revisit only if multiple live links per entitlement or per-link analytics
   become a requirement.

Rejected: (d) alone (does not separate the clocks); (e) (breaks older binaries, entangles claim
and validity clauses); (a) alone (forgeable).

Out of scope: signing invite strings; garbage-collecting expired pending tickets (separate
retention question, Q4); changing access-expiry semantics.

## Open owner decisions

1. **Pick the option.** Recommended: (b) then (a)-as-display. Alternatives: (c) full entity; (b)
   only, without ever touching the string.
2. **Default link TTL when the API caller omits it.** (i) none — link lives as long as access
   (today's behaviour, recommended for API back-compat); (ii) a fixed default such as 24 h; (iii)
   required field.
3. **Share panel defaults.** Recommended: link 24 h, access none (until revoked). Alternative: keep
   today's 1 h for both.
4. **Expired pending links: keep or prune?** Recommended: keep (they are history, bounded by
   invites created); alternative: prune after a retention window.
5. **May a link outlive its access** (`link_expires_at > expires_at`)? Recommended: reject at
   create time.
6. **Revoke surface for an unclaimed link:** reuse the existing per-entitlement revoke
   (recommended) or add a dedicated "revoke link" action.

## Not verified

- Behaviour of the web redeem screen when the claim is denied with a new reason string (i18n of
  the error) — needs a check during implementation.
- Whether `/api/invites/list` status mapping needs a distinct `LinkExpired` value or can reuse
  `Expired`; decided in the Canvas after Q1.
