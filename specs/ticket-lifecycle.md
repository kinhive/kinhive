# Spec: Ticket Lifecycle

> Living specification — always reflects current expected behavior.
> Updated in the same PR that changes behavior.

## § Ticket Issuance

<!-- Informed by: spdd/analysis/08-ticket-architecture-design.md, [User-story-12] -->

`POST /api/shareTicket` creates a ticket for a Space:

1. The Space must exist (by `docId`)
2. An iroh `DocTicket` is generated via `doc.share(mode, RelayAndAddresses)`
3. A Cedar policy is generated from the ticket's constraints
4. A `TicketEvent::Issued` event is appended to the event log, then materialized into `ticket_state_cache`
5. One or more `TicketEvent::EntitlementCreated` events are appended for the requested `entitlementCount`
6. A `TicketIssued` activity event is recorded

Issued-ticket, entitlement, and consumer-binding reads come from event-log projections materialized in `ticket_state_cache`.

## § Ticket String Format

<!-- Informed by: spdd/prompt/GGQPA-XXX-202605111400-[Canvas]-app-ticket-embedded-entitlement.md -->

The API uses a combined ticket string format: `<DocTicket>#<entitlementId>`.

**Issuance**: Each entitlement in the `TicketResponse` includes a `ticket` field containing the combined string. The owner copies this single string to share with a joiner.

**Joining**: `POST /api/shareJoin` accepts the combined format in the `ticket` field. The backend parses the string by splitting on the last `#` to extract the raw DocTicket and entitlement ID. The `entitlementId` field in `ShareJoinInput` is optional — if present, it overrides any entitlement ID embedded in the ticket string.

**Wire protocol**: Only the raw DocTicket string is sent over the ALPN entitlement claim protocol. The combined format never leaves the HTTP API boundary.

## § Ticket Determinism and Conflict Handling

<!-- Informed by: spdd/analysis/03-connection-security-design.md, [User-story-13] -->

Iroh tickets are deterministic per doc+mode+node under stable network conditions. If a projected ticket for the same document already exists:

- If the existing ticket is `Pending`: the existing ticket is returned (no duplicate created)
- If the existing ticket is `Claimed`: new entitlements are created and a `ReIssued` event transitions the ticket back to `Pending` — existing claimed entitlements are unaffected
- If the existing ticket is `Expired`: new entitlements are created and a `ReIssued` event transitions the ticket back to `Pending` — previously expired entitlements remain expired
- If the existing ticket is `Revoked`: return 409 Conflict ("revoked") — revocation is terminal and cannot be undone

## § Re-Issue State Transitions

<!-- Informed by: [User-story-13] -->

When a ticket is re-issued (from `Claimed` or `Expired` state):

1. New entitlements are created with fresh UUIDs and independent Cedar policies
2. A `TicketEvent::ReIssued { additional_entitlements }` event is emitted
3. Corresponding `TicketEvent::EntitlementCreated` events are emitted for each new entitlement
4. The ticket transitions to `Pending` with the new entitlement count
5. Existing claimed/expired entitlements are preserved — their bindings and status are unchanged
6. A `TicketIssued` activity event is recorded (with "Re-issued" prefix)

This enables the owner to invite new peers without revoking existing peers' access.

## § Ticket Statuses

<!-- Informed by: [User-story-12] -->

| Status    | Meaning                        |
| --------- | ------------------------------ |
| `Pending` | Active, can be used for joins  |
| `Claimed` | All entitlement uses exhausted |
| `Revoked` | Manually revoked by owner      |
| `Expired` | Time-based constraint elapsed  |

## § Ticket Revocation

<!-- Informed by: [User-story-12], [User-story-6] -->

`POST /api/tickets/revoke` revokes a ticket:

- A `TicketEvent::Revoked` event sets the projected ticket status to `Revoked`
- Pending projected entitlements for the ticket receive `TicketEvent::EntitlementRevoked`
- Peer grants created through those entitlements are revoked through `PeerEvent::GrantRevoked`
- Peers who joined via this ticket's entitlements retain access until separately revoked if no grant-revocation event applies to them

## § Ticket Constraint System

<!-- Informed by: spdd/analysis/08-ticket-architecture-design.md, [User-story-12] -->

Tickets support composable constraints:

- `MaxUses { max }` — limits total join attempts per entitlement
- `ExpiresAfter { seconds }` — time-limited access from creation
- Unknown constraint variants are silently ignored (forward compatibility)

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
- Projection caches expose the current status used by list and join paths
- Historical events remain in the append-only log for audit and replay

## § Ticket Constraint Updates

<!-- Informed by: [User-story-12] -->

`POST /api/tickets/constraints` updates constraints on an existing ticket:

- Appends a ticket constraint update event
- Replaces the projected ticket constraint set
- Regenerates the Cedar policy in the projected ticket state
- Only works on `Pending` tickets

## § Space Removal Cascades to Tickets

<!-- Informed by: [User-story-12], [User-story-3] -->

When a Space is removed:

- All pending projected tickets for the Space are revoked via events
- Pending entitlements for those tickets are cascade-revoked via events
- Claimed/revoked ticket history remains in the event log for audit
