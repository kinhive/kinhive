# Early Connection Auth: TLS Handshake-Level Rejection Research

## Context

**Goal**: Drop connections from untrusted nodes as early as possible — ideally during (or before) TLS handshake — to avoid leaking even the existence of the server to untrusted peers.

**Background**: rustls historically blocked custom TLS extensions (see [rustls docs on custom extensions](https://docs.rs/rustls/latest/rustls/manual/_04_features/index.html#about-custom-extensions)). With iroh 0.98 using noq instead of quinn for QUIC transport, the question is whether new hooks exist for pre-handshake auth.

## Research Findings

### Stack Analysis

```
iroh 0.98.2
  └── noq 0.18.0 (QUIC transport, replaces quinn)
        └── rustls 0.23.x (TLS crypto, unchanged)
```

**Key finding: noq replaces quinn as the QUIC implementation but still uses rustls for TLS.** The custom TLS extension limitation in rustls is unchanged and they explicitly consider it a "non-feature" with no plans to support it.

### Available Hook Points (iroh 0.98.2)

```mermaid
sequenceDiagram
    participant Scanner as Untrusted Peer
    participant Server as Our Node

    Scanner->>Server: QUIC Initial (ClientHello)
    Note over Server: ❌ No hook exists here
    Server->>Scanner: QUIC Initial (ServerHello)
    Note over Server,Scanner: TLS Handshake completes
    Note over Server: ✅ after_handshake hook fires
    Server->>Scanner: Connection closed (if rejected)
```

The `EndpointHooks` trait provides:

- **`before_connect`** — Intercepts OUTGOING connections only. Not useful for defending against incoming scanners.
- **`after_handshake`** — Fires after TLS handshake completes for both incoming and outgoing. This is our current `AuthHook`. **At this point the server has already responded to the ClientHello, revealing its existence.**

### Verdict: True Pre-Handshake Auth is NOT Possible

With the current iroh/noq/rustls stack, there is **no supported mechanism** to reject connections before or during the TLS handshake for incoming connections. The server will always complete (or attempt) the TLS handshake, revealing its existence.

### NEW: `IncomingFilter` Trait (iroh 0.98.0, PR #3951)

**This is likely what was remembered as "auth hooks in recent versions."**

Iroh 0.98.0 introduced rate-limiting via `IncomingFilter` in the router, which provides staged connection filtering _before_ the connection is fully established:

```mermaid
stateDiagram-v2
    [*] --> Incoming: UDP packet received
    Incoming --> ignore_addr: Silent drop (fastest, server invisible)
    Incoming --> reject_addr: Reject by source address
    Incoming --> Accepting: TLS progresses
    Accepting --> reject_alpn: Reject by ALPN mismatch
    Accepting --> reject_endpoint_id: Reject by peer NodeId (relay: very fast)
    Accepting --> Connection: Fully established
    Connection --> Router: Protocol routing
```

**Filtering stages (from fastest/cheapest to full connection):**

| Stage                | What's known        | Rejection style      | Server visible?      |
| -------------------- | ------------------- | -------------------- | -------------------- |
| `ignore addr`        | Source IP/port only | Silent drop          | No                   |
| `reject addr`        | Source IP/port      | RST-like response    | Possibly             |
| `retry + reject`     | After QUIC retry    | Controlled rejection | Yes (retry sent)     |
| `reject alpn`        | ALPN string         | Post-TLS rejection   | Yes (handshake done) |
| `reject endpoint_id` | Peer's NodeId       | Post-auth rejection  | Yes (handshake done) |

**Key insight for relay connections**: When connection arrives via relay, the `endpoint_id` (peer NodeId) is known _before_ the full TLS handshake (relay includes it in metadata). So `reject endpoint_id` for relay connections is nearly as fast as `ignore addr` for direct connections.

**Implication**: We can implement a NodeId allowlist in `IncomingFilter` that:

- For relay connections: rejects untrusted peers by endpoint_id before full TLS (very fast)
- For direct connections: uses `ignore addr` with a known-good IP set (server invisible to scanners)

**Status**: This is a built-in iroh mechanism (not a fork/custom layer). Should be the primary approach.

## Alternative Approaches (Ranked by Feasibility)

### A. Current: `after_handshake` whitelist (already implemented) ✅

- **What**: Our `AuthHook` rejects unknown peers after TLS completes.
- **Leaks**: Server existence (handshake completes before rejection).
- **Effort**: Done.

### B. QUIC Retry Token / Validation Token

- **What**: noq's `ValidationTokenConfig` and `HandshakeTokenKey` trait could require a valid retry token in the Initial packet. Without a valid token, the server responds with a Retry packet (standard QUIC flow) but could be configured to silently drop unknowns.
- **Leaks**: Retry packet still reveals existence; silent drop would need custom noq behavior.
- **Effort**: Medium — requires investigating noq's `ValidationTokenConfig` for pre-shared token enforcement.
- **Status**: Needs prototype.

### C. Secret ALPN as Coarse Filter

- **What**: Use a secret/rotating ALPN that only authorized nodes know. In QUIC, ALPN is inside the encrypted ClientHello, so a passive observer can't see it. But the server still responds to any ClientHello.
- **Leaks**: Server existence (it still responds to the handshake). However, ALPN mismatch causes immediate handshake failure, reducing attack surface.
- **Effort**: Low — iroh already supports `set_alpns()` and ALPN-based filtering.
- **Limitation**: iroh uses fixed protocol ALPNs; would need a custom wrapper ALPN layer or fork.

### D. UDP-Level Silent Drop (Port Knocking)

- **What**: Before processing any QUIC packets, require a pre-auth UDP "knock" packet with a shared secret or HMAC. The server's UDP socket only starts processing QUIC after a valid knock.
- **Leaks**: Nothing — server is invisible to scanners.
- **Effort**: High — requires wrapping iroh's UDP socket layer or implementing at the firewall/eBPF level.
- **Status**: Concept only.

### E. Relay-Only Mode (Hide Direct Address)

- **What**: Don't advertise direct addresses. Only accept connections via relay servers that themselves enforce auth.
- **Leaks**: Relay server exists, but the backend server's direct address is hidden.
- **Effort**: Low-Medium — iroh already supports relay-only operation via `RelayMode`.
- **Trade-off**: All traffic routes through relay (latency + bandwidth cost).

### F. Fork noq for Pre-Initial Filtering

- **What**: Modify noq to check a pre-shared token in the QUIC Initial packet's token field before processing the ClientHello.
- **Leaks**: Nothing if implemented correctly (silent drop for invalid tokens).
- **Effort**: Very high — requires maintaining a noq fork and deep QUIC knowledge.
- **Status**: Last resort.

## Recommendation (Updated)

1. **Immediate**: Implement `IncomingFilter` with NodeId allowlist — this is the supported first-party mechanism in iroh 0.98.0. For relay connections, unknown peers are rejected before full handshake. For direct connections, unknown IPs can be silently dropped.
2. **Short term**: Keep `after_handshake` auth (option A) as fallback — already deployed, provides defense-in-depth for any connections that pass the filter.
3. **Medium term**: Investigate option B (Validation Token) — for direct connections where IP isn't pre-known, this could add token-based pre-handshake auth.
4. **Long term**: Consider option D (UDP-level port knocking with eBPF) only if IncomingFilter + Validation Token are insufficient.

## Phase 1: Validate `ValidationTokenConfig` Approach

- [ ] Read noq 0.18 source for `ValidationTokenConfig` and `HandshakeTokenKey` trait
- [ ] Determine if `HandshakeTokenKey` can enforce a pre-shared secret in the Initial packet's token field
- [ ] Prototype: configure noq to require a pre-shared token and verify that connections without it are silently dropped (no Retry packet sent)
- [ ] If viable: integrate with iroh's `Builder::server_config()` or equivalent

## Phase 2: Integrate with Entitlement System

- [ ] If Phase 1 succeeds: derive per-ticket connection tokens from entitlement IDs
- [ ] Include connection token in the `DocTicket` shared with authorized peers
- [ ] Rotate tokens when entitlements are revoked

## Phase 3: Evaluate Stealth in Practice

- [ ] Scan test: verify that unauthorized nodes get no response (not even a Retry)
- [ ] Measure latency impact of token validation on legitimate connections
- [ ] Document the security model upgrade in `docs/03-connection-security.md`

## Acceptance Criteria

- [ ] Clear determination of whether pre-handshake rejection is achievable with noq 0.18
- [ ] If yes: working prototype that silently drops connections from nodes without valid tokens
- [ ] If no: documented alternative approach with implementation plan
- [ ] Updated security model documentation
