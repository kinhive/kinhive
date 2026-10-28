# User Story 32: Space Invite as User-Facing Primitive

## Status

- State: Done
- Readiness: All phases complete
- Priority: High
- Depends on: Story 18 (per-space directional trust) ✅, Story 13 (additive entitlements) ✅
- Sequence: Step 3 of bilateral trust analysis recommended sequencing

## Story

As a user sharing content, I want to create and send "Space Invites" rather than raw DocTickets, so that the sharing experience is decoupled from Iroh's transport internals and I can share from any node that holds the content.

## Context

Currently the `/api/shareCreate` and `/api/shareJoin` endpoints deal directly with iroh `DocTicket`s — which encode a specific node address, a capability level, and the namespace key. This couples the user-facing sharing model to the transport layer. The bilateral trust analysis (step 3) recommends introducing a **Space Invite** as the user-facing unit:

- A Space Invite wraps a `space_id`, `entitlement_id`, and `source_nodes` list
- All invites are read-only (write capability is a separate trust concern)
- The same space can have different invites from different source nodes
- Under the hood, the app constructs a `DocTicket` at join time from invite data

## Acceptance Criteria

### AC-1: Space Invite data model

- [x] Define `SpaceInvite { space_id, entitlement_id, source_nodes, created_at }` domain type
- [x] SpaceInvite serializes to/from a compact string (base32 or similar) for sharing
- [x] The serialized format does NOT embed the namespace secret key — it's always read-only

### AC-2: Invite creation API

- [x] `POST /api/invites/create` accepts `{ space_id, entitlement_config? }` and returns a `SpaceInvite` string
- [x] `source_nodes` defaults to `[our_node_id + relay_url]` (the creating peer)
- [x] An entitlement is automatically created for the invite (reusing existing entitlement infrastructure)
- [x] Trust is NOT required for invite creation — any node holding the space can create invites

### AC-3: Invite redemption API

- [x] `POST /api/invites/redeem` accepts `{ invite_string }` and performs the join flow
- [x] Internally constructs a `DocTicket` from the invite's `space_id` + resolved `source_nodes`
- [x] Claims the entitlement (first-claimer-wins binding)
- [x] Emits `SpaceTrustGranted` events (provider trusts joiner for this space)
- [x] Emits `PeerEvent::GrantCreated` for the peer state
- [x] Returns the same result as current `shareJoin` (joined share info)

### AC-4: Replace legacy share endpoints

- [x] `POST /api/shareTicket` is removed — replaced by `POST /api/invites/create`
- [x] `POST /api/shareJoin` is removed — replaced by `POST /api/invites/redeem`
- [x] `POST /api/shareCreate` is kept (it creates spaces, not invites)
- [x] Frontend updated to use new invite endpoints exclusively
- [x] Legacy DocTicket string format no longer accepted by any public endpoint
- [x] Migration note: raw DocTickets remain an internal implementation detail (constructed at join time from invite data)

> **Note**: During implementation phases 1–3, legacy endpoints may coexist temporarily to keep the system functional. AC-4 is satisfied when Phase 4 (removal) is complete. Do not ship without completing removal.

### AC-5: Wildcard trust integration

- [x] When redeeming an invite, check if the source peer has wildcard trust for the joiner
- [x] If wildcard trust exists, skip explicit per-space trust emission (already covered)

## Out of Scope

- Write capability delegation (content authoring by non-owners)
- Multi-source invite resolution (trying multiple source_nodes in order) — future enhancement
- Invite revocation/expiry beyond existing entitlement expiry
- Protocol-layer extraction (step 4 in sequence)

## Technical Notes

- `source_nodes` points to the peer sharing with you, not the original document creator
- The same Space can have different invites from different sources (multi-source)
- Entitlement binding still works (first-claimer-wins per entitlement)
- Under the hood, the app generates the DocTicket at join time from the invite data + live node resolution
- Tickets become an internal transport detail, not a user-facing concept

## Implementation Phases

### Phase 1: Domain type + serialization

- `SpaceInvite` struct in `src/domain/`
- Compact serialization (postcard + base32)
- Unit tests for round-trip

### Phase 2: Creation endpoint

- `POST /api/invites/create`
- Wires up entitlement creation
- Integration test

### Phase 3: Redemption endpoint

- `POST /api/invites/redeem`
- Constructs DocTicket internally, runs join pipeline
- Integration test with full round-trip (create → redeem)

### Phase 4: Remove legacy endpoints

- Remove `/api/shareCreate` and `/api/shareJoin`
- Update frontend to use invite endpoints
- Remove DocTicket serialization from public API surface

## Archive

- archived: 2026-10-28
