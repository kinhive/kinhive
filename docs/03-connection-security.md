# Part 3: Connection Security

> **Status:** Implemented for current scope. The `EndpointHooks` whitelist (`auth.rs`) is live.
> Authorization and capability flow remains ticket-based (`DocTicket` + `shareJoin`).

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

Capability invitation semantics and capability-type evolution are documented in
[Part 1: Content Sharing](./01-content-sharing.md) to keep capability policy in
one place.

## Relay-Assisted Discovery Requirements

When direct connectivity is not immediately possible, relay-assisted discovery is
an acceptable bootstrap path for ticket holders.

- A ticket holder may use shared relay infrastructure to discover/reach the
  owner node identified in the ticket.
- Relay responsibility is limited to rendezvous/connectivity facilitation.
- Relay must not learn share metadata, capability semantics, filenames, or
  document contents.
- Relay visibility should be limited to transport-level existence/routing data
  (for example node ID presence and forwarding state).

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

`auth.rs` installs an `EndpointHooks` implementation. After every incoming TLS handshake on managed ALPNs (iroh-docs, iroh-blobs, iroh-gossip), the remote peer's `EndpointId` is checked against an in-memory whitelist. Unknown peers are **always rejected** — the only way to admit a peer is via the ticket-join flow (`shareJoin`).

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

If this direction is revisited later, additional in-connection capability proofs
can still deliver equivalent security in practice when they are verified before
iroh-docs/blobs state access inside the same encrypted QUIC connection.

---

## Desktop Packaging Assumptions (Tauri/Electron Readiness)

This section captures security assumptions that must hold when packaging the web
control plane in a desktop shell.

### Trust Boundaries

- The backend process remains the source of truth for authorization decisions.
- The desktop renderer (WebView/Chromium) is untrusted for capability checks.
- Local filesystem writes stay enforced server-side (mount RO/RW checks and
  capability checks), not only in UI.

### Path and Filesystem Controls

- Path selection must go through an adapter boundary (path-picker abstraction)
  so browser prompt logic can be replaced with native file dialogs.
- Selected paths should be canonicalized and validated in backend handlers
  before watcher/sync activation.
- Symlink and traversal handling should continue to be treated as untrusted
  input at backend boundaries.

### Runtime Hardening Expectations

- Disable remote content loading in packaged desktop builds.
- Restrict IPC to explicit allowlisted commands; avoid generic "eval" channels.
- Keep node integration disabled in renderer contexts unless explicitly needed.
- Keep app updates signed and integrity-verified (package signature + channel).

### Credential and Ticket Handling

- Tickets are bearer capabilities and should be treated as secrets in desktop
  logs and crash reports.
- Clipboard copy flows should avoid persistent debug logging of ticket values.
- Persisted trust/permission stores should remain local-only and user-scoped.

### Operational Notes

- Desktop packaging should not weaken current ticket/whitelist flow.
- Any future native bridge must preserve existing API behavior and security
  checks so browser and desktop variants stay equivalent.
