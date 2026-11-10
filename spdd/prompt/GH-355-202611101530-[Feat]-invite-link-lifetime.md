# REASONS Canvas: Invite link lifetime separate from access lifetime

## Linked Work Items

- Story: GH-355 — an unredeemed invite link has no lifetime of its own.
- Analysis: `spdd/analysis/GH-355-202611101415-[Analysis]-invite-link-lifetime.md` (Round 1,
  owner decisions 2026-11-10; § Resolved decisions is binding for this Canvas).
- Depends on: GH-354 / PR #357 (one fresh entitlement per invite string).
- Deferred follow-up: GH-361 — retention of expired pending links (not in this Canvas).
- Specs touched by the implementation (not by this Canvas): `specs/ticket-lifecycle.md`,
  `specs/authorization.md` § "Entitlement Claim Flow".

## R — Requirements

### Goal

An invite link gets its own deadline, enforced by the issuer at claim time, independent of how
long the access it grants lasts. "Link valid 24 h, access valid 1 year" becomes expressible.

### In Scope

1. Phase 1 — `link_expires_at` stored on `TicketEvent::Issued`, projected onto the ticket and its
   entitlements, enforced in the claim gate only.
2. `POST /api/invites/create` requires `linkTtlSecs`; two create-time 400s (missing TTL; link
   deadline after access deadline).
3. `linkExpiresAt` on the create response and on `GET /api/invites/list` items.
4. Share panel: two lifetime controls with UI defaults (link 24 h; access 1 year or "no term"),
   a pending-invite list with "revoke invite", and "revoke access" for claimed entitlements, both
   on the existing `POST /api/entitlements/revoke`.
5. Phase 2 — the deadline copied into the invite string as display-only metadata; the join form
   shows "link valid until …" before redeeming.

### Out of Scope

- Signing invite strings; trusting the string's deadline anywhere on the issuer.
- Retention / pruning of expired pending links (GH-361). They stay as history.
- A first-class share-link entity, a new revoke endpoint or a new ticket event.
- Any change to access-expiry semantics (`expires_at`, `ExpiresAfter`, sweep, Cedar).
- A default link TTL on the server; data migration (no users yet).

### Acceptance Criteria

- [ ] AC1 A claim of a pending entitlement at or after `link_expires_at` is denied with
      `"invite link expired"`; no `EntitlementClaimed` is written.
- [ ] AC2 A claim before `link_expires_at` succeeds; after the link deadline passes the claimed
      access stays valid until `expires_at` (or forever with no access term).
- [ ] AC3 `POST /api/invites/create` without `linkTtlSecs` (or with `0`) returns 400
      `"linkTtlSecs is required and must be a positive number of seconds"`; nothing is issued.
- [ ] AC4 `POST /api/invites/create` whose `createdAt + linkTtlSecs` is after the effective access
      deadline returns 400 `"invite link cannot outlive the access it grants"`; nothing is issued.
      With no access term the request is accepted.
- [ ] AC5 Create and list responses carry `linkExpiresAt`; a pending item past it lists as
      `expired`.
- [ ] AC6 Revoking a pending entitlement via `POST /api/entitlements/revoke` writes
      `EntitlementRevoked` and touches no grant; the panel labels it "revoke invite" (pending) and
      "revoke access" (claimed).
- [ ] AC7 A legacy `Issued` event without `link_expires_at` replays unchanged and its entitlements
      claim exactly as before.
- [ ] AC8 (phase 2) The invite string round-trips `link_expires_at`; a string without it and a
      string with an unknown extra field both parse; the join form shows the deadline and hides it
      when absent or undecodable.

### Non-functional Requirements

- No new artefact that grows without bound (one optional field per issued ticket).
- No new Cedar clause; the claim check is a plain timestamp comparison under the existing
  per-ticket lock.
- Every new UI string exists in `i18n/en.mts` and `i18n/pl.mts`.

## E — Entities

```mermaid
classDiagram
  class Issued {
    ticket_id
    created_at
    expires_at Option
    link_expires_at Option NEW
    constraints
  }
  class TicketRow {
    status
    expires_at
    link_expires_at NEW
  }
  class EntitlementRow {
    entitlement_id
    status
    expires_at
    link_expires_at NEW
    claimed_by
  }
  class SpaceInvite {
    space_id
    entitlement_id
    source_nodes
    edge_capability
    link_expires_at Option NEW display-only
  }
  Issued --> TicketRow : projects
  TicketRow --> EntitlementRow : copies deadlines
  EntitlementRow --> SpaceInvite : encoded into
```

- `TicketEvent::Issued.link_expires_at: Option<String>` — RFC 3339 UTC, `#[serde(default)]`.
  Every invite created after this change carries `Some`; `None` only in legacy events.
- Projection: `TicketProjection.ticket` and each `StoredEntitlement` gain `link_expires_at`, copied
  the same way `expires_at` is (`projection_cache.rs:690`). No SQL column: issued tickets and
  entitlements are rebuilt from the event log, and the cache holds `TicketState` as JSON
  (`ticket_state_cache.state_json`, `sql/migrations/0000_init.sql:45`), so an optional field with
  `#[serde(default)]` deserializes from cached rows as-is.
- Derived state "link expired" = `status == Pending && link_expires_at <= now`. Not stored, no
  event (analysis § Option set, state diagram).
- `SpaceInvite.link_expires_at: Option<String>` with
  `#[serde(default, skip_serializing_if = "Option::is_none")]`; `SpaceInvite` keeps no
  `deny_unknown_fields`, so older parsers ignore it.

## A — Approach

### Chosen Strategy

Analysis option (b), then (a) as display-only (decision 1). The issuer stores and enforces the link
deadline; the string only shows it. Access validity is untouched: Cedar keeps one clause for
access, the sweep keeps cascading on `expires_at` only.

### Rejected Alternatives

- (a) alone — the unsigned string is forgeable.
- (c) share-link entity — duplicates the pending entitlement after #357; new events, projection,
  GC.
- (d) shorter UI default — cannot separate the clocks.
- (e) `ClaimBefore` constraint variant — older binaries fail to deserialize it
  (`domain/ticket_policy.rs:723`), and it entangles claim and validity clauses.
- A server-side default link TTL — rejected by decision 2; a missing TTL is a 400.

### Migration / Rollout

Phase 1 and phase 2 may ship as separate PRs (phase 2 stacked on phase 1). No data migration and no
schema change: legacy events project `None`, and cached `ticket_state_cache` rows deserialize because
the new field is `#[serde(default)]`. Old clients that omit `linkTtlSecs` get a 400 — intended
(decision 2), the generated client is regenerated in the same PR.

## S — Structure

```mermaid
graph LR
  UI[ShareDetails panel] -->|createInvite linkTtlSecs| API[handlers/invites.rs]
  API --> SVC[services/invite_service.rs create_invite]
  SVC -->|Issued with link_expires_at| ES[(ticket event store)]
  ES --> PC[store/projection_cache.rs]
  CLAIM[protocol/entitlement_claim.rs] -->|reads link_expires_at| PC
  UI -->|revokeEntitlement| REV[handlers/entitlements.rs existing]
  JOIN[JoinShareForm] -->|decode display-only| STR[invite string]
```

### New Files

- `packages/web/src/client/invite-meta.mts` — pure `decodeInviteMeta(invite: string)` returning
  `{ linkExpiresAt?: string }` or `null`; base32 + JSON decode mirroring `space_invite.rs`
  `from_string_repr`, never throws.

### Modified Files

- `packages/backend/src/domain/ticket_reducer.rs` — `Issued.link_expires_at`.
- `packages/backend/src/store/projection_cache.rs` — projection fields, pending read-as-expired
  (`:756-762`) also honours `link_expires_at` for `Pending` rows only.
- No SQL migration: issued tickets and entitlements are event-replay projections
  (`ticket_state_cache.state_json`), not columns to alter.
- `packages/backend/src/protocol/entitlement_claim.rs` — link-deadline check.
- `packages/backend/src/services/invite_service.rs` — compute deadlines, both validations, embed
  the deadline in `SpaceInvite` (phase 2).
- `packages/backend/src/domain/space_invite.rs` — optional field (phase 2).
- `packages/backend/src/api_types.rs` — `InviteCreateInput.link_ttl_secs`,
  `InviteCreateResponse.link_expires_at`, `InviteListItem.link_expires_at`.
- `packages/backend/src/handlers/invites.rs` — pass-through and OpenAPI annotations.
- `packages/web/src/client/generated/openapi.{json,d.ts}`, `openapi.zod.mts` — regenerated.
- `packages/web/src/client/api-rest.mts` — `revokeEntitlement(entitlementId)` binding to the
  existing endpoint.
- `packages/web/src/client/components/ShareDetails.tsrx` — two controls, pending-invite list,
  revoke wording.
- `packages/web/src/client/components/JoinShareForm.tsrx` — "link valid until" line (phase 2).
- `packages/web/src/client/i18n/en.mts`, `pl.mts` — new strings.
- `specs/ticket-lifecycle.md` — matrix row + rule id bound to the AC1 test (implementation PR).

### Removed Files

None.

### External Contracts

`POST /api/invites/create` request:

| Field            | Type           | Required | Meaning                                                  |
| ---------------- | -------------- | -------- | -------------------------------------------------------- |
| `spaceId`        | string         | yes      | unchanged                                                |
| `linkTtlSecs`    | integer ≥ 1    | **yes**  | link deadline = `createdAt + linkTtlSecs`                |
| `expiresAt`      | RFC 3339       | no       | access deadline, unchanged                               |
| `constraints`    | constraint set | no       | unchanged; `expires_after` also sets the access deadline |
| `edgeCapability` | string         | no       | unchanged                                                |

Responses: `InviteCreateResponse` and `InviteListItem` gain `linkExpiresAt: string | null`
(always set for new invites). 400 reasons, verbatim:

- `linkTtlSecs is required and must be a positive number of seconds`
- `invite link cannot outlive the access it grants`

Claim ALPN deny reason (new): `invite link expired`.

Invite string (phase 2): JSON key `link_expires_at`, RFC 3339 UTC with second precision
(`2026-11-11T14:30:00Z`). Displayed in the join form in the viewer's locale and time zone
(`Intl.DateTimeFormat`, date + time, no seconds).

## O — Operations

```mermaid
sequenceDiagram
  participant P as Share panel
  participant A as invites API
  participant S as invite_service
  participant E as event store
  participant J as Joiner node
  participant C as claim gate
  P->>A: create spaceId, linkTtlSecs, expiresAt
  A->>S: create_invite
  S->>S: reject missing or zero TTL (400)
  S->>S: link = created + ttl, access = effective expires_at
  S->>S: reject link after access (400)
  S->>E: Issued with link_expires_at
  S-->>P: invite string with display deadline, linkExpiresAt
  J->>C: claim entitlement
  C->>C: lock ticket, existing revoked and expired checks
  C->>C: pending and now >= link_expires_at gives deny
  C->>C: Cedar ticket and entitlement policies unchanged
  C->>E: EntitlementClaimed
```

### Create (`invite_service::create_invite`)

1. `link_ttl_secs` absent or `0` ⇒ `AppError::bad_request` (reason 1). Validate before any event
   is written.
2. `created_at = now`; `link_expires_at = created_at + link_ttl_secs`.
3. Effective access deadline = `expiresAt` if given, else `created_at + durationSecs` of an
   `expires_after` constraint, else none — the same derivation the projection uses
   (`projection_cache.rs:673,690`); when both are given, the earlier one.
4. Access deadline present and `link_expires_at > access deadline` ⇒ `bad_request` (reason 2).
   Equal is allowed.
5. Emit `Issued { …, link_expires_at: Some(..) }`; encode `link_expires_at` into `SpaceInvite`
   (phase 2).

### Claim (`entitlement_claim.rs`)

Under the existing per-ticket lock, after the revoked/expired/foreign-binding checks and before
the Cedar gates: if the entitlement is `Pending` and `link_expires_at` is `Some(t)` and
`now >= t` ⇒ `deny("invite link expired")`. A claimed entitlement never reaches this branch.

### Projection / list

Pending read-as-expired (`:756-762`) uses `min(link_expires_at, expires_at)` over the values
present; claimed rows use `expires_at` only. `InviteListItem.status` therefore reads `expired` for
a pending link past its deadline; `linkExpiresAt` lets a client tell which clock ran out.

### Share panel

- Controls: "Link valid for" — default 24 h, always set (no "no term" option); "Access valid for"
  — default 1 year, with a "No term" choice that omits `expiresAt`. The existing `expiresAt` →
  `expires_after { durationSecs }` conversion (`ShareDetails.tsrx:84-87`) stays for access.
- Client-side guard mirrors reason 2 (disable submit with an inline message); the server stays
  authoritative.
- Pending-invite list from `listInvites`: per row "Revoke invite" while `pending`, "Revoke access"
  once `claimed`; both call `revokeEntitlement`.

### Join form (phase 2)

`decodeInviteMeta` on input change; when it returns a deadline, show "Link valid until {date}";
past deadline shows "This link has expired" as a hint only — the redeem button stays enabled and
the issuer decides.

## N — Norms

- Issuer authoritative: nothing on the issuer reads the string's `link_expires_at`.
- Timestamps RFC 3339 UTC in events and API; locale formatting only in the UI.
- Validation errors are `AppError::bad_request` with the exact strings above (tests assert them).
- New backend tests carry `/// Spec: specs/<file>.md § "<heading>"` lines (spec-links gate).
- English code comments without history narration; i18n keys in both locales.
- OpenAPI artefacts regenerated in the same commit as the API change.

## S — Safeguards

### Tests

- Backend unit (`entitlement_claim.rs`): AC1 claim after link expiry denied; AC2 claim before
  link expiry, then access still valid after the link deadline; AC7 legacy `Issued` without the
  field claims as before.
- Backend unit (`invite_service.rs` / handler): AC3 missing and zero `linkTtlSecs` ⇒ 400 with no
  event written; AC4 link after `expiresAt` ⇒ 400, link after `expires_after` ⇒ 400, link equal
  to access accepted, no access term accepted.
- Backend unit (`ticket_reducer.rs`): `Issued` JSON without `link_expires_at` deserializes.
- Backend unit (`space_invite.rs`, phase 2): round-trip with the field; string without it parses.
- Integration: AC5 list shows `expired` + `linkExpiresAt` for a pending past-deadline link; AC6
  revoking a pending entitlement leaves existing grants intact.
- Web unit: `decodeInviteMeta` (valid, absent field, garbage); ShareDetails defaults (24 h /
  1 year), "No term" omits `expiresAt`, revoke wording by status.

### Static / Lint Rules

`cargo fmt`, `clippy -D warnings`, `pnpm lint`, `pnpm format:check`, `pnpm check:spec-links`,
generated-artifacts-in-sync.

### Observability

The claim deny reason `invite link expired` is logged like the existing deny reasons; no new
metric.

### Rollback Plan

Revert the PR(s). Events written with `link_expires_at` stay readable by the reverted binary only
if the field is ignored — `TicketEvent` has no `deny_unknown_fields`, so a reverted reducer drops
the field and the link falls back to the access clock. No data repair needed.

## Consistency check

- Every AC maps to a test in § Tests; both 400 reasons appear in R, S (contracts), O and Tests.
- Decision 1 → A; 2 → AC3, O create step 1; 3 → O share panel; 4 → Out of Scope (GH-361);
  5 → AC4, O create step 4; 6 → AC6, O share panel.
- No new endpoint, no new event, no Cedar change — consistent across A, S and O.
