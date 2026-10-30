# Spec: Ticket Lifecycle

> Living specification — always reflects current expected behavior.
> Updated in the same PR that changes behavior.

## § Ticket Issuance

<!-- Informed by: spdd/analysis/08-ticket-architecture-design.md, [User-story-12], [User-story-32] -->

`POST /api/invites/create` creates an invite (and underlying ticket) for a Space:

1. The Space must exist (by `spaceId`)
2. An iroh `DocTicket` is generated internally via `doc.share(Read, RelayAndAddresses)`
3. A Cedar policy is generated from the ticket's constraints
4. A `TicketEvent::Issued` event is appended to the event log, then materialized into `ticket_state_cache`
5. A `TicketEvent::EntitlementCreated` event is appended for the invite's entitlement
6. A `TicketIssued` activity event is recorded
7. A `SpaceInvite` string is returned (`shinv1_<BASE32(JSON)>`) containing `space_id`, `entitlement_id`, and `source_nodes`

Issued-ticket, entitlement, and consumer-binding reads come from event-log projections materialized in `ticket_state_cache`.

## § Invite String Format

<!-- Informed by: [User-story-32] -->

The API uses Space Invite strings as the user-facing sharing primitive: `shinv1_<BASE32_NOPAD(JSON)>`.

**Structure**: `SpaceInvite { space_id, entitlement_id, source_nodes: [{ node_id, relay_url? }] }`

**Issuance**: `POST /api/invites/create` returns the invite string in the `invite` field. The owner copies this single string to share with a joiner.

**Redemption**: `POST /api/invites/redeem` accepts the invite string in the `invite` field. The backend parses the invite, constructs a `DocTicket` internally from the `space_id` + `source_nodes`, claims the entitlement remotely, and runs the join pipeline.

**Wire protocol**: Only the raw DocTicket string is sent over the ALPN entitlement claim protocol. The invite format never leaves the HTTP API boundary. On successful claim, the owner's ALPN handler emits both `EntitlementClaimed` (marks entitlement grantee) and `ConsumerBound` (increments ticket use count) events.

## § Ticket Determinism and Conflict Handling

<!-- Informed by: spdd/analysis/03-connection-security-design.md, [User-story-13] -->

Iroh tickets are deterministic per doc+mode+node under stable network conditions. If a projected ticket for the same document already exists:

- If the existing ticket is `Pending`: the existing ticket is returned (no duplicate created)
- If the existing ticket is `Claimed`: new entitlements are created and a `ReIssued` event transitions the ticket back to `Pending` — existing claimed entitlements are unaffected
- If the existing ticket is `Expired`: new entitlements are created and a `ReIssued` event transitions the ticket back to `Pending` with the re-share window — previously expired entitlements remain expired
- If the existing ticket is `Revoked`: return 409 Conflict ("revoked") — revocation is terminal and cannot be undone

## § Re-Issue State Transitions

<!-- Informed by: [User-story-13] -->

When a ticket is re-issued (from `Claimed` or `Expired` state):

1. New entitlements are created with fresh UUIDs and independent Cedar policies, deriving their window (creation anchor, expiry, constraints) from the re-share window exactly as on first issuance
2. A `TicketEvent::ReIssued { additional_entitlements, window }` event is emitted, where `window { created_at, expires_at, constraints }` is the re-share window. When `window` is absent (events written before it existed), the original ticket window is kept and replay is unchanged
3. Corresponding `TicketEvent::EntitlementCreated` events are emitted for each new entitlement
4. The ticket transitions to `Pending` with the new entitlement count and its window resets to the re-share window: the `created_at` anchor moves to the re-share time (Cedar `ExpiresAfter` re-anchors) and `expires_at` becomes the new deadline
5. Existing claimed/expired entitlements are preserved — their bindings, status and windows are unchanged
6. A `TicketIssued` activity event is recorded (with "Re-issued" prefix)

The window reset is what makes a re-share after a passed redemption deadline produce claimable invitations: without it the projection rebuilds every new entitlement from the original `Issued` window and both the ticket and its fresh entitlements project as expired. Bound tests: `claim_security::reissued_invite_after_deadline_passes_is_claimable`, `claim_security::reissue_window_survives_projection_rebuild`.

This enables the owner to invite new peers without revoking existing peers' access.

## § Ticket Statuses

<!-- Informed by: [User-story-12] -->

| Status    | Meaning                                              |
| --------- | ---------------------------------------------------- |
| `Pending` | Active, can be used for joins                        |
| `Claimed` | At least one entitlement claimed, bound to a grantee |
| `Revoked` | Manually revoked by owner                            |
| `Expired` | Time-based constraint elapsed                        |

Use-count exhaustion is not a status and not expiry — it gates new claims only
and never cascades into grant revocation, while expiry additionally cascades
into grant revocation at the enforcement sweep (AUTH-004 in
specs/authorization.md § "Entitlement Claim Flow").

## § Ticket Revocation

<!-- Informed by: [User-story-12], [User-story-6] -->

`POST /api/tickets/revoke` revokes a ticket:

- A `TicketEvent::Revoked` event sets the projected ticket status to `Revoked`
- Revocation is valid from both `Pending` and `Claimed` states (e.g., share removal revokes all active tickets regardless of claim status)
- Pending projected entitlements for the ticket receive `TicketEvent::EntitlementRevoked`
- Peer grants created through those entitlements are revoked through `PeerEvent::GrantRevoked`
- Peers who joined via this ticket's entitlements retain access until separately revoked if no grant-revocation event applies to them

## § Ticket Constraint System

<!-- Informed by: spdd/analysis/08-ticket-architecture-design.md, [User-story-12] -->

Tickets support composable constraints:

- `{"type": "max_uses", "max": N}` — caps the claims that bind a new grantee; the already-bound node's re-claim is idempotent and never consumes use-count (CONFORM-003)
- `{"type": "expires_after", "durationSecs": N}` — time-limited access from creation
- An unknown constraint `type` is rejected at deserialization (the request fails); there is no ignore-unknown fallback

Constraints generate Cedar `when` clauses via `TicketPolicyEngine`.

## § Entitlement Creation

<!-- Informed by: [User-story-12] -->

Each ticket can have multiple entitlements (via `entitlementCount`):

- Each entitlement gets a random UUID
- Has its own Cedar policy (scoped to `principal == Entitlement::"{uuid}"`)
- Starts pending with no grantee binding in the ticket projection
- `max_uses` defaults to 1 if not specified via constraints

## § Entitlement Revocation

<!-- Informed by: [User-story-12] -->

`POST /api/entitlements/revoke` revokes a specific entitlement:

- A `TicketEvent::EntitlementRevoked` event sets the projected entitlement status to `Revoked`
- Returns 404 if the entitlement does not exist in the projection

## § Entitlement Listing

<!-- Informed by: [User-story-12] -->

`GET /api/entitlements?ticketId=X` lists entitlements for a ticket:

- Returns all projected entitlements with their current status, grantee, and use count

## § Ticket Expiry Cleanup

<!-- Informed by: [User-story-12], [User-story-9] -->

Expired tickets are represented by events and projections:

- Expiry enforcement emits expiry/revocation events for tickets and entitlements whose constraints are no longer satisfied
- The enforcement sweep appends `TicketEvent::EntitlementExpired` for each entitlement it cascade-revokes; the projection then marks that entitlement `Expired` with its expiry processed, so the cascade cannot repeat (AUTH-011 in specs/authorization.md § "Periodic Authorization Enforcement"). `EntitlementRevoked` remains the owner-driven revocation event
- Projection caches expose the current status used by list and join paths
- Historical events remain in the append-only log for audit and replay

## § Ticket Constraint Updates

<!-- Informed by: [User-story-12], [User-story-105] -->

`POST /api/tickets/constraints` updates constraints on an existing ticket:

- Appends a ticket constraint update event
- **TLC-001.** The request's constraint list replaces the projected ticket constraint set exactly:
  constraints omitted from the request are dropped from the projection and from the response. The
  projected expiry follows the set's `expires_after` (`created_at + durationSecs`; absent → no
  deadline), and the Cedar policies in the projected ticket state — the ticket's own and every
  entitlement's, the latter being the claim gate — are regenerated from the new set.
  ([User-story-105])
- **TLC-002.** A `ConstraintsUpdated` event written as a lone `new_max_uses` (the shape used before
  the full-set payload) decodes and replays as a max-uses-only update: only the `max_uses`
  constraint is replaced and the rest of the set is left untouched. ([User-story-105])
- Only works on `Pending` tickets; any other status answers `400`

## § Space Removal Cascades to Tickets

<!-- Informed by: [User-story-12], [User-story-3] -->

When a Space is removed:

- All pending projected tickets for the Space are revoked via events
- Pending entitlements for those tickets are cascade-revoked via events
- Claimed/revoked ticket history remains in the event log for audit
