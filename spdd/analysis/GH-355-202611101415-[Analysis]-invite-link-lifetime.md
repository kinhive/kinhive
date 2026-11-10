# Analysis: An unredeemed invite link has no lifetime of its own

## Status

- State: Active
- Readiness: Canvas-ready. All six owner decisions are answered (§ Resolved decisions, § Round 1);
  the Canvas is `spdd/prompt/GH-355-202611101530-[Feat]-invite-link-lifetime.md`.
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

Chosen (Round 1, decision 1): **(b), then (a) as display-only**. The other options stay below
with the reasons they were rejected.

### (a) Embed `expires_at` in the invite string — chosen as phase 2, display-only

Add an optional `link_expires_at` to `SpaceInvite`. The redeemer can show it (R3). The issuer
must **not** trust it: the string is unsigned, so anyone can edit the JSON. A real guarantee
still needs the issuer to hold the same deadline (that is option b) or to sign the payload with
its node key (new format version, new verification path, key-rotation story).

### (b) Separate `link_expires_at` on the issued ticket / entitlement — CHOSEN (phase 1)

A new field carried by `Issued` (and on the entitlement), checked in the claim gate only:
`claim allowed ⇔ now < link_expires_at` (absent ⇒ no link limit; only legacy events lack it,
because every new invite must carry it — decision 2). `expires_at` keeps meaning
"access ends". Once claimed, the link clock is irrelevant. Revoking an unclaimed link =
`EntitlementRevoked` on a pending entitlement, which already exists and touches no grant (R1).
Old events have no field ⇒ `#[serde(default)]` ⇒ unchanged behaviour (R4).

### (c) First-class "share link" entity — rejected

A `ShareLink { link_id, ticket_id, entitlement_id?, link_expires_at, status }` with its own
events (`LinkCreated`, `LinkRevoked`, `LinkExpired`, `LinkRedeemed`), many per ticket. Clean
model, list/revoke UI per link, but a new projection, new endpoints, new sweep branch, and new
retention rules for dead links. After #357 a link is already 1:1 with an entitlement, so the
entity largely duplicates the pending entitlement.

### (d) UI-only shorter default — rejected

Change the share panel default. It cannot separate the two clocks: any `expires_at` short
enough to protect the link also ends the access. **Not enough** — it fails the core question;
it only moves the trade-off.

### (e) Link TTL as a Cedar constraint variant (`ClaimBefore { durationSecs }`) — rejected

Reuses the constraint pipeline and Cedar rendering. But an unknown constraint variant fails
deserialization on older binaries (`ticket_policy.rs:723`), and the Cedar clause would have to
apply only at claim, not at later validity — the policy currently uses one clause for both.
Listed for completeness; it is (b) wearing a constraint's clothes, with a worse back-compat story.
It stays rejected: the unknown-variant deserialization test at `domain/ticket_policy.rs:723` pins
exactly the break an older binary would hit.

### Comparison

| Criterion                        | (a) embed only | (a)+(b) embed + store — **CHOSEN** | (b) store         | (c) link entity        | (d) UI default | (e) constraint         |
| -------------------------------- | -------------- | ---------------------------------- | ----------------- | ---------------------- | -------------- | ---------------------- |
| Separates link and access clocks | no guarantee   | yes                                | yes               | yes                    | **no**         | yes                    |
| R1 revoke unclaimed only         | no             | yes (existing event)               | yes               | yes                    | no             | yes                    |
| R3 visible to receiver           | yes (offline)  | yes (offline)                      | only after a call | only after a call      | no             | only after a call      |
| R4 old invites unchanged         | yes            | yes                                | yes               | yes (no link = legacy) | yes            | **old binaries break** |
| Trust story                      | forgeable      | issuer enforces                    | issuer enforces   | issuer enforces        | n/a            | issuer enforces        |
| New events / projections         | 0              | 1 field                            | 1 field           | ~4 events + 1 proj.    | 0              | 1 variant              |
| Growth (R6)                      | none           | none                               | none              | dead links need GC     | none           | none                   |
| Rough cost                       | S              | S–M                                | S                 | L                      | XS             | M                      |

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

## Impact map (for the chosen path)

| Area                                | Change                                                                                                                                                                                                                                         |
| ----------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `TicketEvent::Issued` / entitlement | Optional `link_expires_at`, `#[serde(default)]`; projected into the event-replay projection (`ticket_state_cache.state_json`, no SQL column).                                                                                                  |
| `projection_cache.rs:756-762`       | A pending entitlement reads as expired when past `link_expires_at` (if set) or `expires_at`; a claimed one ignores `link_expires_at`.                                                                                                          |
| Claim ALPN (`entitlement_claim.rs`) | One check under the existing lock, before the Cedar gates: pending + past `link_expires_at` ⇒ deny `"invite link expired"`.                                                                                                                    |
| Cedar                               | Unchanged. Access validity stays on `ExpiresAfter`/`expires_at`.                                                                                                                                                                               |
| Sweep (`peer_service.rs`)           | Unchanged: an unclaimed entitlement has no grants to cascade. The earliest-deadline scan (`projection_cache.rs:159-171`) need not wake for link deadlines.                                                                                     |
| `POST /api/invites/create`          | **Required** `linkTtlSecs` (decision 2): absent ⇒ 400; derived link deadline after `expiresAt` ⇒ 400 (decision 5). OpenAPI pair + `openapi.zod.mts` regen.                                                                                     |
| `GET /api/invites/list`             | `linkExpiresAt` on `InviteListItem`; status reflects link expiry for pending items.                                                                                                                                                            |
| Invite string (phase 2)             | Optional `link_expires_at` in `SpaceInvite`, display-only; older parsers ignore it.                                                                                                                                                            |
| Web form + i18n                     | Two controls: link valid for (default 24 h) and access valid for (default 1 year, or "no term") — decision 3; "revoke invite" / "revoke access" wording — decision 6; receiver-side "link valid until" on redeem. New strings in every locale. |
| Spec                                | `specs/ticket-lifecycle.md` matrix gains the `link_expires_at` row; new rule id bound to the claim-deny test.                                                                                                                                  |
| Back-compat                         | Legacy events without the field keep today's behaviour; no data migration (no users yet). Expired pending links are kept as history (decision 4; retention → #361).                                                                            |

## Recommendation (phased — adopted in Round 1)

1. **Phase 1, smallest real guarantee — option (b):** issuer-stored `link_expires_at` on `Issued`,
   enforced in the claim gate only. `POST /api/invites/create` requires `linkTtlSecs`; the server
   never invents a link lifetime, so a request without it is a 400 (decision 2). A link deadline
   after the access deadline is a 400 at create (decision 5); with no access term there is nothing
   to compare. Create and list return `linkExpiresAt`. The share panel gets two controls: link
   valid for (default 24 h) and access valid for (default 1 year, or "no term") — UI defaults only;
   the access TTL stays optional (decision 3). Revoking a pending link reuses
   `POST /api/entitlements/revoke`; the UI labels it "revoke invite" while pending and "revoke
   access" once claimed — no new endpoint or event (decision 6). Satisfies R1, R2, R4, R5, R6.
2. **Phase 2 — (a) as display:** copy the deadline into the invite string so the receiver sees it
   before redeeming (R3). Display-only; the issuer remains authoritative, so no signature.
3. **Not now — (c):** revisit only if multiple live links per entitlement or per-link analytics
   become a requirement.

Rejected: (d) alone (does not separate the clocks); (e) (breaks older binaries, entangles claim
and validity clauses); (a) alone (forgeable).

Out of scope: signing invite strings; the retention rule for expired pending links (they are kept
as history — decision 4; the rule is deferred to #361); changing access-expiry semantics.

## Resolved decisions

Answers recorded verbatim from the GH-355 comment "Owner decisions recorded" (walkthrough
2026-11-10). They supersede the earlier recommendations where they differ.

1. **Pick the option.** — **Option** — (b) a separate `link_expires_at` on the issued ticket, then
   (a) the deadline copied into the invite string as **display-only** (issuer stays authoritative,
   no signing).
2. **Default link TTL when the API caller omits it.** — **API contract** — the link TTL is
   **required** on `POST /api/invites/create`; a request without it is rejected (400). The server
   never invents a link lifetime. This supersedes the analysis's "no default" recommendation.
3. **Share panel defaults.** — **Share-panel defaults** — link 24 h; access 1 year; access may also
   be set to "no term". Both are UI defaults: access TTL is already `Option<String>`
   (`domain/ticket_reducer.rs:39`) and the panel already sends `expiresAt` →
   `expires_after { durationSecs }` (`ShareDetails.tsrx:29,84-87,280-284`).
4. **Expired pending links.** — **Expired pending links** — kept as history. The retention rule is
   deferred to #361 (`state:deferred`, blocked by this issue).
5. **May a link outlive its access** (`link_expires_at > expires_at`)? — **No link outliving its
   access** — reject at create (400) when `link_expires_at > expires_at`; with no access term there
   is nothing to compare.
6. **Revoke surface for an unclaimed link.** — **Revoke surface** — reuse the existing
   per-entitlement revoke; no dedicated endpoint or event. UI wording only: "revoke invite" while
   pending, "revoke access" once claimed.

Consequence kept visible: decisions 2 and 5 are create-time rejections; the implementation must not
fall back to a default.

Answered by: baterja, 2026-11-10.

## Round 1 — owner decisions (2026-11-10)

Change log of this revision:

- Decision 1 — § Option set and the comparison table mark (b) + (a)-display as chosen; (c), (d)
  and (e) are headed "rejected" with their reasons; (e) cites the deserialization test.
- Decision 2 — Impact map and Recommendation make `linkTtlSecs` required (400 when absent); the
  "no default, the link lives as long as access" alternative is retired.
- Decision 3 — Recommendation and Impact map name the UI defaults (link 24 h, access 1 year or
  "no term"); the "same short default for both clocks" alternative is retired.
- Decision 4 — Out of scope and Back-compat point the retention rule at #361; expired pending links
  are kept.
- Decision 5 — Recommendation and Impact map state the second create-time 400.
- Decision 6 — Recommendation reuses `POST /api/entitlements/revoke` with UI wording only.
- Status is `Canvas-ready`; § Open owner decisions became § Resolved decisions; § Not verified
  drops the item the answers settled and records where the Canvas settles the other.

## Not verified

- Behaviour of the web redeem screen when the claim is denied with a new reason string (i18n of
  the error) — needs a check during implementation.
- `/api/invites/list` status for a pending link past its deadline: the Canvas reuses `expired` and
  adds `linkExpiresAt`, so a client can tell the two clocks apart; confirm during implementation
  that no client branches on a pending-only status.
