# Spec: Ticket Lifecycle

> Living specification — always reflects current expected behavior.
> Updated in the same PR that changes behavior.

## § Ticket Issuance

<!-- Informed by: docs/08-ticket-architecture.md, current implementation -->

`POST /api/shareTicket` creates a ticket for a Space:

1. The Space must exist (by `docId`)
2. An iroh `DocTicket` is generated via `doc.share(mode, RelayAndAddresses)`
3. A Cedar policy is generated from the ticket's constraints
4. The ticket is persisted with `find_or_create_issued` (idempotent — iroh generates deterministic tickets for the same doc+mode+node)
5. Entitlement records are created (one or more, per `entitlementCount`)
6. A `TicketIssued` activity event is recorded

## § Ticket Determinism and Conflict Handling

<!-- Informed by: docs/03-connection-security.md -->

Iroh tickets are deterministic per doc+mode+node under stable network conditions. If a ticket for the same document already exists in the database:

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

- The ticket status is set to `Revoked`
- All entitlements for the ticket are cascade-revoked
- Peers who joined via this ticket's entitlements retain access until separately revoked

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
- Starts pending with no grantee binding
- `max_uses` defaults to 1 if not specified via constraints

## § Entitlement Revocation

<!-- Informed by: current implementation -->

`POST /api/entitlements/revoke` revokes a specific entitlement:

- The entitlement status is set to `Revoked`
- Returns 404 if the entitlement does not exist

## § Entitlement Listing

<!-- Informed by: current implementation -->

`GET /api/entitlements?ticketId=X` lists entitlements for a ticket:

- Returns all entitlements with their current status, grantee, and use count

## § Ticket Expiry Cleanup

<!-- Informed by: current implementation -->

Expired tickets are cleaned up automatically:

- On `list_issued()`, tickets past their `expires_at` are transitioned to `Expired`
- Expired, unclaimed tickets are then removed from the database
- Claimed tickets that have expired are retained for audit

## § Ticket Constraint Updates

<!-- Informed by: current implementation -->

`POST /api/tickets/constraints` updates constraints on an existing ticket:

- Replaces the ticket's constraint set
- Regenerates the Cedar policy
- Only works on `Pending` tickets

## § Space Removal Cascades to Tickets

<!-- Informed by: current implementation -->

When a Space is removed:

- All pending tickets for the Space are revoked
- All entitlements for those tickets are cascade-revoked
- Claimed/revoked tickets remain in the database for audit
