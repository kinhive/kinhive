# Spec: Authorization

> Living specification — always reflects current expected behavior.
> Updated in the same PR that changes behavior.

## § Peer Identity via TLS

<!-- Informed by: docs/03-connection-security.md -->

Iroh uses TLS 1.3 with RFC 7250 Raw Public Keys. Each node's Ed25519 keypair is its identity. After the QUIC handshake, the remote peer's `EndpointId` is cryptographically established.

## § Whitelist Enforcement

<!-- Informed by: docs/03-connection-security.md -->

After every incoming TLS handshake on managed ALPNs (iroh-docs, iroh-blobs, iroh-gossip), the remote peer's `EndpointId` is checked against an in-memory whitelist:

- **Strict mode** (default): Unknown peers are rejected. The only way to admit a peer is via the ticket-join flow with a valid entitlement.
- **Open mode**: All peers are accepted (used for development/testing).
- Unmanaged ALPNs always pass through (e.g., custom sub-protocols).

The whitelist check happens after the TLS handshake is complete. An unknown peer can initiate a full 1-RTT handshake and only gets rejected once the handshake finishes.

## § Whitelist Persistence

<!-- Informed by: [User-story-6] -->

Whitelisted peer IDs are persisted in `trusted_peers.json`. On startup:

- All persisted peer IDs are restored to the in-memory whitelist
- Invalid peer ID strings are skipped with a warning log

## § Ticket-Based Access

<!-- Informed by: docs/03-connection-security.md, docs/08-ticket-architecture.md -->

An iroh `DocTicket` is not addressed to a specific peer. It contains:

- The owner's node address + relay URLs
- A `NamespaceCapability` (Read or Write access to the document)
- The owner's node public key

Any holder of the ticket can join the document. The ticket provides transport-level access.

## § Entitlement Model

<!-- Informed by: docs/03-connection-security.md, docs/08-ticket-architecture.md -->

When a share owner issues a ticket, one or more entitlements are created:

- Each entitlement has a unique random UUID
- Linked to an `issued_ticket_id` (FK with cascade delete)
- Starts with `status = pending` and `grantee_node_id = NULL`
- Can be configured with `max_uses`, `expires_at`, and a per-entitlement Cedar policy

## § Entitlement Claim Flow

<!-- Informed by: docs/03-connection-security.md -->

When a joiner calls `shareJoin` with an `entitlementId`:

1. The entitlement MUST exist, be pending, and not expired/revoked
2. If `grantee_node_id` is NULL, it is atomically bound to the joiner's nodeId (first-claim binding)
3. If `grantee_node_id` is already set, it MUST match the requester — otherwise the join is rejected
4. The entitlement's Cedar policy is evaluated
5. On success, `use_count` is incremented and status transitions if max reached

## § Entitlement Security Properties

<!-- Informed by: docs/03-connection-security.md -->

| Property               | Guarantee                                                                       |
| ---------------------- | ------------------------------------------------------------------------------- |
| Node binding           | Entitlement binds to exactly one nodeId on first claim                          |
| Replay resistance      | Same nodeId can rejoin (within max_uses); different nodeId cannot reuse         |
| Independent revocation | Each entitlement can be revoked individually                                    |
| Cascade revocation     | Revoking a ticket cascades to all its entitlements                              |
| Transport independence | Raw ticket duplication is harmless — authorization requires a valid entitlement |
| Cedar policy scoping   | Each entitlement carries its own Cedar policy, evaluated per-join               |
| Ticket binding         | Entitlement is verified to belong to the ticket being joined                    |

## § Peer Revocation

<!-- Informed by: [User-story-6] Phase 1 -->

When a peer is revoked via `POST /api/peers/revoke`:

- The peer is removed from the trusted peers store
- All peer grants for the peer are removed from the grant store
- Any active read-sync tasks for shares previously granted to the peer are stopped
- The peer is removed from the AuthHook whitelist
- A `PeerRevoked` activity event is recorded

## § Per-Share Peer Revocation

<!-- Informed by: [User-story-6] Phase 1 -->

When a peer's access to a specific share is revoked via `POST /api/peers/revokeShare`:

- The peer's grant for that specific share is removed
- The read-sync task for the revoked share is stopped
- If no other grants remain for that peer, the peer is also removed from the whitelist and trusted peers

## § Ticket Revocation Cascade

<!-- Informed by: [User-story-6] Phase 1 -->

When a ticket is revoked via `POST /api/tickets/revoke`:

- All entitlements associated with the ticket are revoked (cascade delete)
- All peer grants that were created via those entitlements are identified and removed
- For each affected grant's share, the read-sync task **on this node** is stopped (node-local operation; does not affect remote peers' sync tasks)
- If a peer has no remaining grants after cascade removal, the peer is also removed from the whitelist

> **Note**: Remote peers are not immediately disconnected. Existing connections continue until the peer attempts to reconnect, at which point the whitelist check rejects them. This is an Iroh 0.98.x limitation (no per-peer connection close API).

## § Peer Grant Updates

<!-- Informed by: current implementation -->

A peer's grant capability can be updated (e.g., Read → Write or Write → Read) via `POST /api/peers/grant`. The grant store is updated atomically.

## § Periodic Authorization Enforcement

<!-- Informed by: [User-story-6] Phase 2 -->

A background task runs every 10 seconds and enforces continuous authorization:

1. **Entitlement expiry**: Entitlements with `expires_at` in the past (status `pending` or `claimed`) are marked as `expired`.
2. **Grant cascade**: Peer grants linked to newly-expired entitlements via `granted_via_entitlement_id` are identified and removed.
3. **Sync task cleanup**: Read-sync tasks for affected shares are stopped (node-local; does not affect remote peers).
4. **Whitelist cleanup**: Peers with no remaining grants are removed from the AuthHook whitelist.
5. **Activity logging**: An `EntitlementExpired` activity event is recorded for each expired entitlement.

This ensures that time-limited access (via `ExpiresAfter` constraints) is automatically revoked without manual intervention.

## § Defence-in-Depth Layers

<!-- Informed by: docs/03-connection-security.md, docs/08-ticket-architecture.md -->

Authorization uses multiple independent layers:

1. **TLS identity**: Cryptographic peer authentication (iroh built-in)
2. **AuthHook whitelist**: In-memory allowlist checked after every handshake
3. **Peer grant store**: Persistent per-share, per-peer capability records
4. **Cedar policy evaluation**: Declarative constraint checking at join time
5. **Entitlement binding**: Per-claim node binding prevents unauthorized reuse
