# User Story 24: Active Peer Disconnection on Access Revocation

## Status

- State: Done
- Readiness: Implemented — all three phases (tracking, disconnection, deny-list) in place
- Priority: High (security gap — closed)
- Depends on: Story 6 (authorization enforcement — Done), Story 25 (Iroh upgrade — Done)
- Related: Story 6 (this story implements the "active disconnection" gap identified in Story 6 Phase 1)

## Story

As a share owner, I want revoked peers to be immediately disconnected from my node, so that access revocation takes effect in real-time rather than waiting for the next connection attempt to be rejected.

## Problem

When a peer's access is revoked (via `POST /api/peers/revoke` or `POST /api/peers/revokeShare`), the revocation is recorded in the event store and the peer's grant is removed from the projection cache. However, if the peer already has an active QUIC connection, that connection remains open. The peer can continue syncing until:

1. The connection naturally drops (timeout, network change)
2. The authorization enforcement loop runs (every 10s) and detects the mismatch
3. The peer disconnects and attempts to reconnect (rejected at handshake)

This creates a window where a revoked peer still has active access.

## Research Findings (Iroh 0.98.x)

No per-peer disconnect API exists in Iroh (including v1.0.0-rc.0). However, the building blocks are available:

| API                                     | Purpose                                       |
| --------------------------------------- | --------------------------------------------- |
| `Connection::close(error_code, reason)` | Close a specific QUIC connection              |
| `EndpointHooks::after_handshake`        | Intercept and reject connections at handshake |
| `Connection::weak_handle()`             | Track connections without keeping them alive  |
| `WeakConnectionHandle::upgrade()`       | Get strong handle to call `.close()`          |
| `Connection::remote_id()`               | Identify which peer a connection belongs to   |

No upstream GitHub issues exist requesting this functionality.

## Proposed Approach: Connection Registry

### Phase 1: Connection tracking

1. Implement `EndpointHooks` with an `after_handshake` hook
2. On each handshake: record `(EndpointId → Vec<WeakConnectionHandle>)` in a shared `DashMap`
3. Clean up stale entries when `upgrade()` returns `None`

### Phase 2: Active disconnection

1. On access revocation: look up the peer's `EndpointId` in the registry
2. `upgrade()` each `WeakConnectionHandle` to `Connection`
3. Call `connection.close(REVOKED_ERROR_CODE, b"access revoked")`
4. Add the peer to a deny-list

### Phase 3: Deny-list enforcement

1. In the `after_handshake` hook, check the deny-list before accepting
2. Return `AfterHandshakeOutcome::Reject` for denied peers
3. Expire deny-list entries after the trust model handles rejection

## Acceptance Criteria

- [ ] Revoked peer's active connection is closed within 1 second of revocation
- [ ] Revoked peer cannot re-establish a connection
- [ ] Connection registry does not leak memory (weak handles cleaned up)
- [ ] Non-revoked peers are unaffected
- [ ] Integration test: connect → revoke → verify disconnect

## Scope Out

- Rate limiting connections from unknown peers
- DDoS protection at the QUIC layer
- Peer reputation scoring

## Archive

- archived: 2026-10-28
