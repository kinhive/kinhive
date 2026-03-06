# Part 3: Connection Security

> **Status:** Partially implemented. The `EndpointHooks` whitelist (`auth.rs`) is live.
> The `kinhive-auth` custom ALPN approach described in §"Planned" is the next step.

---

## Goal: Block Untrusted Peers Before Any Information Leak

**Principles:**

1. Verify peer identity BEFORE touching iroh-docs / iroh-blobs state
2. Use cryptographic capability tokens derived from the shared `DocTicket`
3. Disconnect immediately on verification failure, without leaking state
4. Support both first connections (1-RTT) and reconnections (0-RTT)

---

## How iroh Actually Authenticates Peers

Iroh uses **TLS 1.3 with RFC 7250 Raw Public Keys**. Each node's Ed25519 keypair is its identity — the public key IS the "certificate". During the QUIC handshake both sides present and verify each other's raw public key. By the time `after_handshake` fires, the remote peer's `EndpointId` (= their node public key) is cryptographically established.

This means **iroh's TLS already solves peer identity** — you always know exactly who you are talking to after the handshake. What it does NOT solve is **authorization**: knowing who someone is doesn't mean they should access your documents.

---

## Ticket Model (What iroh DocTickets Actually Are)

An iroh `DocTicket` is **not** addressed to a specific peer. It contains:

- Alice's node address + relay URLs (so Bob can reach her)
- A `NamespaceCapability` — read-only or read-write access to the document
- Alice's node's public key (embedded in the address)

Any holder of the ticket can join the document. The ticket is the capability. When `shareJoin` is called with a ticket, the imported peer node IDs are added to the whitelist — this is how the current auth flow works.

```
Out-of-band delivery (Signal, QR code, etc.)
Alice ──[DocTicket]──► Bob

Contents of DocTicket:
  alice_node_addr: (NodeId + relay URLs)
  namespace_capability: NamespaceCapability::Read(secret_key)

Bob calls shareJoin(ticket):
  1. Iroh imports the namespace capability (grants doc access internally)
  2. ticket.nodes → extracted node IDs → added to in-memory whitelist
  3. Bob connects to Alice; Alice's after_handshake sees Bob is whitelisted ✅
```

Tickets are not automatically stored anywhere — the application is responsible for persisting them.

---

## Out-of-Band Ticket Exchange

**Problem:** A new peer needs to reach Alice and join her document. This bootstrap must happen securely without revealing Alice's state to untrusted parties.

**Solution:** Alice generates a `DocTicket` via `shareTicket` and sends it out-of-band. The ticket contains everything Bob needs to connect.

### Out-of-Band Exchange Methods

| Method | Security | Convenience | Best For |
|--------|----------|-------------|----------|
| **QR Code (in person)** | ✅ High (visual) | ✅ Easy | New friend, photo sharing |
| **Signal/WhatsApp** | ✅ High (E2E encrypted) | ✅ Easy | Existing contact |
| **PGP Email** | ✅ High (signed) | ⚠️ Complex | Key infrastructure users |
| **Print on paper** | ✅ Very High | ⚠️ Low | Paranoid setup, offline-first |
| **Phone call (read aloud)** | ✅ Medium (voice verification) | ⚠️ Tedious | Emergency access |

### Discovery of Alice's Node ID

Alice's `NodeId` is NOT secret — it is her cryptographic public key. Knowing it doesn't reveal her IP, content, or documents. It's equivalent to knowing someone's PGP fingerprint. Bob learns it from the ticket.

### Preventing MITM During Bootstrap

The `DocTicket` is internally signed / capability-bound. An attacker who intercepts the ticket and modifies it will produce an invalid capability that Alice will reject when Bob's node presents it. An attacker who creates a fresh ticket with their own node ID gives Bob access to the attacker's content — not useful.

---

## Currently Implemented: `after_handshake` Whitelist

`auth.rs` installs an `EndpointHooks` implementation. After every incoming TLS handshake on managed ALPNs (iroh-docs, iroh-blobs, iroh-gossip), the remote peer's `EndpointId` is checked against an in-memory whitelist. Unknown peers are rejected in **strict mode** (`kinhive_STRICT_AUTH=1`).

```
Bob                                   Alice
 |                                      |
 |── QUIC + TLS 1.3 (1-RTT) ──────────►|  Ed25519 raw public key handshake
 |◄─────────────────────────────────── |
 |                            after_handshake fires:
 |                            is Bob's EndpointId whitelisted?
 |                              ✅ yes → accept
 |                              ❌ no  → close (strict mode)
 |
 |── iroh-docs sync ──────────────────►|
```

**Limitation:** The whitelist check happens after the TLS handshake is already complete. An unknown peer can initiate a full 1-RTT handshake and only gets rejected once the handshake finishes. For the iroh-docs/blobs protocol layers, the peer cannot do anything useful without being whitelisted, but the handshake resources are consumed.

---

## Planned: `kinhive-auth` ALPN + Capability Token

The goal is to have a dedicated ALPN that verifies a capability token as the very first application message, **before the peer is permitted to speak on any iroh-docs/blobs ALPN**. This rejects unauthorized peers one step earlier: after their TLS identity is established, but before they touch any document state.

### Capability Token

The client derives a 32-byte token from the `DocTicket`'s namespace secret key:

```rust
// Both sides share the same NamespaceSecret from the DocTicket
let token = blake3::hash(
    &[b"kinhive-auth-v1", namespace_secret.as_bytes()].concat()
);
```

This is zero-roundtrip additional key exchange — the secret is already in the ticket.

### Connection Flow

#### First Connection (1-RTT mandatory)

On first contact between two nodes there is no cached TLS session — 0-RTT is not available.

```
Bob                                   Alice
 |                                      |
 |── QUIC connect, ALPN: kinhive-auth ─►|
 |◄── TLS 1.3 handshake (1-RTT) ──────►|  Ed25519 identity established
 |                            after_handshake fires:
 |                            EndpointId whitelisted ✅ (from shareJoin)
 |                                      |
 |── open unidirectional stream ───────►|
 |── write: capability token (32B) ────►|  read token
 |                            blake3 verify against expected token
 |                              ✅ valid  → proceed to iroh-docs
 |                              ❌ invalid → close connection
```

Total: 1 RTT for TLS + 1 half-RTT for token delivery. The token verification
happens before any iroh-docs/blobs ALPN is opened.

#### Reconnection (0-RTT capable)

After the first successful connection, iroh caches up to `DEFAULT_MAX_TLS_TICKETS`
TLS session tickets per remote node. On the next connection, the client can use
`Connecting::into_0rtt()` to send data before the handshake completes.

```
Bob                                   Alice
 |                                      |
 |── QUIC ClientHello ─────────────────►|
 |   (TLS session ticket included)      |
 |── early data stream: token (32B) ───►|  IncomingZeroRttConnection
 |                            read capability token from early stream
 |                            (remote_id not yet confirmed — note below)
 |◄── TLS handshake completes ─────────►|  Ed25519 identity confirmed
 |                            after_handshake fires: whitelist check
 |                            cross-check: cached token matches this EndpointId
 |                              ✅ both checks pass → proceed to iroh-docs
 |                              ❌ either fails    → close
```

**Important caveats for 0-RTT:**

- `IncomingZeroRttConnection::remote_id` may not be set until the full handshake
  completes. The token alone cannot be trusted in isolation — the server must
  wait for `after_handshake` to confirm the `EndpointId` matches the node that
  is expected to hold this token.
- 0-RTT data is inherently susceptible to **replay attacks** in the QUIC model.
  Mitigate with a short-lived nonce embedded in the token (e.g., BLAKE3 of
  `namespace_secret || unix_minute`), accepted only within a ±60-second window.
- 0-RTT is only possible on **reconnections**. First-time connections always use
  the 1-RTT path above.

#### Sequence Diagram

```mermaid
sequenceDiagram
    participant B as Bob (Peer)
    participant A as Alice (Iroh Node)

    Note over B,A: First connection (1-RTT, no cached session)

    B->>A: QUIC connect (ALPN: kinhive-auth)
    A->>B: TLS 1.3 handshake (1-RTT)
    Note over A: after_handshake: whitelist check ✅
    B->>A: unidirectional stream: capability token
    Note over A: verify token (blake3 of namespace secret)
    alt Token valid
        Note over A: ✅ whitelist confirmed, open iroh-docs
    else Token invalid
        A->>B: close connection
    end

    Note over B,A: Reconnection (0-RTT, cached TLS session ticket)

    B->>A: QUIC ClientHello + TLS session ticket
    B->>A: early data stream: token (0-RTT)
    Note over A: IncomingZeroRttConnection: read token, cache it
    A->>B: TLS handshake completes
    Note over A: after_handshake: EndpointId confirmed
    Note over A: cross-check cached token vs EndpointId
    alt Both checks pass
        Note over A: ✅ proceed to iroh-docs/blobs
    else Either check fails
        A->>B: close connection
    end
```

### Replay Protection for 0-RTT Tokens

```rust
// Token includes a time-bounded nonce
fn make_capability_token(namespace_secret: &NamespaceSecret) -> [u8; 32] {
    let unix_minute = SystemTime::now()
        .duration_since(UNIX_EPOCH).unwrap()
        .as_secs() / 60;  // changes every 60 seconds
    
    *blake3::hash(
        &[b"kinhive-auth-v1", namespace_secret.as_bytes(), &unix_minute.to_le_bytes()].concat()
    ).as_bytes()
}

// Server accepts tokens valid within ±1 minute window (allow for clock skew)
fn verify_capability_token(token: &[u8; 32], namespace_secret: &NamespaceSecret) -> bool {
    let now_minute = current_unix_minute();
    [-1i64, 0, 1].iter().any(|offset| {
        let expected = make_capability_token_at(namespace_secret, (now_minute as i64 + offset) as u64);
        constant_time_eq(token, &expected)
    })
}
```

---

## Metadata Leak Prevention

```
During capability token verification:
  ✅ DO: Verify token before loading any doc/blob state
  ✅ DO: Use constant-time comparison for token check
  ✅ DO: Close connection silently on failure
  ❌ DON'T: Send "invalid token" or any error response
  ❌ DON'T: Respond differently for wrong token vs expired nonce
  ❌ DON'T: Log IP addresses

After authentication:
  ✅ DO: Check permission per-request
  ✅ DO: Return generic timeout for unauthorized resource access
  ❌ DON'T: Confirm document existence to unauthorized peer
```

---

## Key Properties

| Property | Status |
|----------|--------|
| Ed25519 peer identity via TLS | ✅ Implemented (iroh built-in) |
| Whitelist enforcement post-handshake | ✅ Implemented (`auth.rs`) |
| `kinhive-auth` ALPN + capability token (1-RTT) | 🔲 Planned |
| 0-RTT early data token on reconnection | 🔲 Planned |
| Replay protection (time-bounded nonce) | 🔲 Planned |

---

## Future Enhancement: In-Handshake Authentication

> This section describes a **potential future direction** that is not achievable
> with current library versions and would require upstream changes.

The ideal flow would embed an authentication token *inside the TLS handshake
messages themselves*, so the server can reject unknown peers before the handshake
completes — consuming zero server resources for untrusted peers.

**Two ways this could work:**

### Option A: Custom TLS Extension

A custom TLS `ClientHello` extension carries a signed capability token. The server
reads it during handshake and aborts (`handshake_failure` alert) before any
application data is exchanged.

**Why this isn't available today:** `rustls` (the TLS library used by iroh) does
not support custom TLS extensions and has explicitly stated this is a non-goal:

> *"OpenSSL allows an application to add arbitrary TLS extensions … We don't
> support this."*  — `rustls` source, `manual/features.rs`

If `rustls` ever adds standardised extension support (e.g., ALPS — Application-
Layer Protocol Settings, draft-vvv-tls-alps), this could be revisited. Forking
`rustls` or iroh for this purpose is not recommended.

### Option B: Replace the `ClientCertVerifier`

iroh's `ClientCertificateVerifier` only receives the raw public key bytes. If
iroh were extended to allow injecting a custom `ClientCertVerifier`, that verifier
could combine identity check + capability check in one step.

**Why this isn't available today:** iroh 0.96.1 does not expose a method to
replace the TLS verifier on `Endpoint::Builder`. The `TlsConfig` is constructed
internally. This would require a PR to iroh to expose this customisation point.

### Practical Impact

The `kinhive-auth` ALPN approach (§ Planned above) delivers equivalent security in
practice: the capability token is verified before iroh-docs/blobs state is
accessed, within the same QUIC connection that already encrypted the transport.
The distinction between "before handshake completes" and "first stream after
handshake" is a resource-cost difference for the server, not a cryptographic
security difference.
