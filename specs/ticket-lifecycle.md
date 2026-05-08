# Spec: Ticket Lifecycle

> Living specification — always reflects current expected behavior.
> Updated in the same PR that changes behavior.

## § Ticket Issuance

<!-- Informed by: docs/08-ticket-architecture.md, current implementation -->

`POST /api/shareTicket` creates a ticket for a Space:

1. The Space must exist (by `docId`)
2. An iroh `DocTicket` is generated via `doc.share(mode, RelayAndAddresses)`
3. A Cedar policy is generated from the ticket's constraints
4. A `TicketEvent::Issued` event is appended to the event log, then materialized into `ticket_state_cache`
5. One or more `TicketEvent::EntitlementCreated` events are appended for the requested `entitlementCount`
6. A `TicketIssued` activity event is recorded

The mutable `issued_tickets`, `entitlements`, and `issued_ticket_consumers` tables are not part of the runtime schema after Phase D. Issued-ticket, entitlement, and consumer-binding reads come from event projections.

## § Ticket Determinism and Conflict Handling

<!-- Informed by: docs/03-connection-security.md -->

Iroh tickets are deterministic per doc+mode+node under stable network conditions. If a projected ticket for the same document already exists:

- If the existing ticket is `Pending`: the existing ticket is returned (no duplicate created)
- If the existing ticket is `Claimed`: return 409 Conflict ("already fully claimed")
- If the existing ticket is `Revoked`: return 409 Conflict ("revoked")
- If the existing ticket is `Expired`: return 409 Conflict ("expired")

The caller must revoke or re-share the folder to generate a fresh ticket in these cases.

## § Ticket Statuses

<!-- Informed by: current implementation -->

| Status    | Meaning                        |
| --------- | ------------------------------ |
| `Pending` | Active, can be used for joins  |
| `Claimed` | All entitlement uses exhausted |
| `Revoked` | Manually revoked by owner      |
| `Expired` | Time-based constraint elapsed  |

## § Ticket Revocation

<!-- Informed by: current implementation -->

`POST /api/tickets/revoke` revokes a ticket:

- A `TicketEvent::Revoked` event sets the projected ticket status to `Revoked`
- Pending projected entitlements for the ticket receive `TicketEvent::EntitlementRevoked`
- Peer grants created through those entitlements are revoked through `PeerEvent::GrantRevoked`
- Peers who joined via this ticket's entitlements retain access until separately revoked if no grant-revocation event applies to them

## § Ticket Constraint System

<!-- Informed by: docs/08-ticket-architecture.md, current implementation -->

Tickets support composable constraints:

- `MaxUses { max }` — limits total join attempts per entitlement
- `ExpiresAfter { seconds }` — time-limited access from creation
- Unknown constraint variants are silently ignored (forward compatibility)

Constraints generate Cedar `when` clauses via `TicketPolicyEngine`.

## § Entitlement Creation

<!-- Informed by: current implementation -->

Each ticket can have multiple entitlements (via `entitlementCount`):

- Each entitlement gets a random UUID
- Has its own Cedar policy (scoped to `principal == Entitlement::"{uuid}"`)
- Starts pending with no grantee binding in the ticket projection
- `max_uses` defaults to 1 if not specified via constraints

## § Entitlement Revocation

<!-- Informed by: current implementation -->

`POST /api/entitlements/revoke` revokes a specific entitlement:

- A `TicketEvent::EntitlementRevoked` event sets the projected entitlement status to `Revoked`
- Returns 404 if the entitlement does not exist in the projection

## § Entitlement Listing

<!-- Informed by: current implementation -->

`GET /api/entitlements?ticketId=X` lists entitlements for a ticket:

- Returns all projected entitlements with their current status, grantee, and use count

## § Ticket Expiry Cleanup

<!-- Informed by: current implementation -->

Expired tickets are represented by events and projections:

- Expiry enforcement emits expiry/revocation events for tickets and entitlements whose constraints are no longer satisfied
- Projection caches expose the current status used by list and join paths
- Historical events remain in the append-only log for audit and replay

## § Ticket Constraint Updates

<!-- Informed by: current implementation -->

`POST /api/tickets/constraints` updates constraints on an existing ticket:

- Appends a ticket constraint update event
- Replaces the projected ticket constraint set
- Regenerates the Cedar policy in the projected ticket state
- Only works on `Pending` tickets

## § Space Removal Cascades to Tickets

<!-- Informed by: current implementation -->

When a Space is removed:

- All pending projected tickets for the Space are revoked via events
- Pending entitlements for those tickets are cascade-revoked via events
- Claimed/revoked ticket history remains in the event log for audit
