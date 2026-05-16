# REASONS Canvas: Story 18 — Directional Trust Phase 3+4

- **ID**: GGQPA-018-202605162200
- **Story**: [User-story-18] Per-Space Directional Trust Model
- **Phase**: 3 (Trust Negotiation ALPN) + 4 (API + Frontend)
- **Status**: Active

## R — Requirements

### Phase 3: Trust Negotiation Protocol

- ALPN protocol for peers to exchange trust grants on connection
- Granter sends own trust grants to grantee: "I've granted you `can_discover` on spaces X, Y"
- Grantee stores received grants in its local trust state cache
- Protocol is fire-and-forget (push), not request-response

### Phase 4: Trust Management API

- `POST /api/trust/grant` — create or update a trust grant for a specific peer+space
- `DELETE /api/trust/grant` — revoke a trust grant
- `GET /api/trust/grants` — list outgoing grants (I've granted to others)
- `GET /api/trust/discoverable` — list peers/spaces discoverable to the current node

## E — Events & State

### Domain Events (already implemented)

- `TrustEvent::SpaceTrustGranted { granter, grantee, space, caps }`
- `TrustEvent::SpaceTrustUpdated { granter, grantee, space, caps }`
- `TrustEvent::SpaceTrustRevoked { granter, grantee, space }`

### State (already implemented)

- `TrustState { grants: HashMap<String, TrustCaps> }` per (granter, grantee) pair
- Stream key: `trust:{granter}:{grantee}`
- Projection cache: `trust_state_cache` table

### New Protocol Messages

```rust
pub struct TrustAnnouncement {
    pub grants: Vec<TrustGrantInfo>,  // What I've granted to you
}

pub struct TrustGrantInfo {
    pub space_id: String,
    pub capabilities: TrustCaps,
}
```

## A — Assumptions

1. Trust grants are **directional**: granter pushes their grants to the grantee
2. ALPN protocol is **push-only** — granter tells grantee what they've been granted
3. Grantee stores received announcements locally but does NOT emit events for received grants (those are the granter's domain events, stored on granter's node)
4. The ALPN channel is authenticated by iroh (QUIC + TLS), so we know the remote node ID
5. Trust API is local-only — you manage YOUR outgoing grants, not incoming ones

## S — Surfaces

### Phase 3: ALPN Protocol

- New ALPN: `/kinhive/trust-announce/1`
- Handler: `TrustAnnounceHandler` (implements `ProtocolHandler`)
- Client: `announce_trust_to_peer()` helper

### Phase 4: HTTP API

- `POST /api/trust/grant` → `trust_service::grant_trust()`
- `DELETE /api/trust/grant` → `trust_service::revoke_trust()`
- `GET /api/trust/grants` → `trust_service::list_outgoing_grants()`
- `GET /api/trust/discoverable` → `trust_service::list_discoverable()`

## O — Outcomes

1. Peers can exchange trust grants over the network
2. Users can manage trust grants via HTTP API
3. Trust state is visible in `GET /api/peers` response (already works)
4. Foundation for Story 14 provider registry + announcements

## N — Non-Goals

- Frontend UI for trust management (future story)
- Automatic trust negotiation on every connection (explicit trigger only)
- Write-back of received grants to event store (granter is source of truth)
- Trust delegation (Bob can't grant on Alice's behalf)

## S — Safeguards

1. ALPN channel is authenticated — only known peers can exchange trust
2. Received grants are stored locally, not echoed to other peers
3. Trust grant/revoke through event sourcing (`emit_strict`)
4. API validates that granter is the local node (can't forge grants)
5. `MAX_PAYLOAD_BYTES = 64KB` for protocol messages
