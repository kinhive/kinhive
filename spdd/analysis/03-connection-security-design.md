# Part 3: Connection Security

> **Status:** Implemented for current scope. The `EndpointHooks` whitelist (`auth.rs`) is live.
> Authorization uses a two-layer model: Iroh tickets for transport bootstrap,
> entitlements for per-node authorization with Cedar policy evaluation.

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

Any holder of the ticket can join the document. The ticket provides transport-level access. When `shareJoin` is called with a ticket (and an `entitlementId`), the imported peer node IDs are added to the whitelist and the entitlement is claimed — see [Entitlement Model](#entitlement-model-authorization-layer) below.

```
Out-of-band delivery (Signal, QR code, etc.)
Alice ──[DocTicket]──► Bob

Contents of DocTicket:
  alice_node_addr: (NodeId + relay URLs)
  namespace_capability: NamespaceCapability::Read(secret_key)

Bob calls shareJoin(ticket, entitlementId):
  1. Entitlement validated + Cedar policy evaluated (authorization)
  2. Iroh imports the namespace capability (grants doc access internally)
  3. ticket.nodes → extracted node IDs → added to in-memory whitelist
  4. Entitlement binds to Bob's nodeId (first-claim binding)
  5. Bob connects to Alice; Alice's after_handshake sees Bob is whitelisted ✅
```

Tickets are not automatically stored anywhere — the application is responsible for persisting them.

Capability invitation semantics and capability-type evolution are documented in
[Part 1: Content Sharing](./01-content-sharing.md) to keep capability policy in
one place.

## Entitlement Model (Authorization Layer)

Iroh `DocTicket`s are deterministic — the same document + same node always
produce an identical ticket string. This makes them unsuitable as unique
authorization identifiers. The **entitlement model** separates transport
bootstrapping (Iroh ticket) from authorization (per-node grants).

### How It Works

When a share owner issues a ticket (`POST /api/shareTicket`), one or more
**entitlements** are created alongside it. Each entitlement:

- Has a unique random UUID (`entitlement_id`).
- Is linked to an `issued_ticket_id` (FK with ON DELETE CASCADE).
- Starts with `status = "pending"` and `grantee_node_id = NULL`.
- Can be configured with `max_uses`, `expires_at`, and a per-entitlement
  Cedar policy for fine-grained authorization.

```
Owner issues ticket with entitlementCount=2:

  issued_ticket (id=T1, ticket="iroh-doc-xxx…")
      ├── entitlement (id=E1, status=pending, grantee=NULL)
      └── entitlement (id=E2, status=pending, grantee=NULL)
```

### Claim Flow

When a joiner calls `POST /api/shareJoin`, the request includes an
`entitlementId`. The backend:

1. Validates the entitlement exists, is pending, and not expired/revoked.
2. If `grantee_node_id` is NULL, atomically binds it to the joiner's `nodeId`
   (first-claim binding).
3. If `grantee_node_id` is already set, it must match the requester — otherwise
   the join is rejected.
4. Evaluates the entitlement's Cedar policy (principal = `Entitlement::"{id}"`).
5. On success, increments `use_count` and transitions status if max reached.

```
Bob joins with entitlement E1:

  Before: entitlement E1 (status=pending, grantee=NULL)
  After:  entitlement E1 (status=claimed, grantee=Bob's nodeId)

Carol tries E1: ❌ rejected (grantee bound to Bob)
Carol uses E2:  ✅ E2 binds to Carol's nodeId
```

### Security Properties

| Property               | Guarantee                                                                                 |
| ---------------------- | ----------------------------------------------------------------------------------------- |
| Node binding           | Entitlement binds to exactly one `nodeId` on first claim                                  |
| Replay resistance      | Same `nodeId` can rejoin (within `max_uses`); different `nodeId` cannot reuse             |
| Independent revocation | Each entitlement can be revoked individually via `POST /api/entitlements/revoke`          |
| Cascade revocation     | Revoking or deleting a ticket cascades to all its entitlements                            |
| Transport independence | Raw Iroh ticket duplication is harmless — authorization requires a valid entitlement      |
| Cedar policy scoping   | Each entitlement carries its own Cedar policy, evaluated per-join                         |
| Ticket binding         | Entitlement is verified to belong to the ticket being joined (cross-ticket reuse blocked) |

### Identical Tickets and Security

Iroh tickets are **not deterministic** — they embed the issuer's current relay
address and direct addresses, which can change between calls. However, if
network conditions are stable, `doc.share(mode, RelayAndAddresses)` _can_
produce the same ticket string for the same document.

**Why this is safe:**

1. **Ticket string uniqueness is enforced by the projected ticket state.**
   `shareTicket` checks existing projected tickets before emitting new issue
   events. If Iroh returns the same string for the same share and mode, the
   existing pending ticket is reused; non-pending projected tickets return
   `409 CONFLICT`.

2. **Authorization is entitlement-based, not ticket-based.** Even if two peers
   share the same raw Iroh ticket string, each must present a distinct
   `entitlementId` during `shareJoin`. Entitlements are:
   - Generated with random UUIDs (non-guessable).
   - Each bound to exactly one `nodeId` on first claim.
   - Individually revocable.

3. **Entitlement–ticket binding is validated.** The `share_join` handler verifies
   that the presented `entitlementId` belongs to the `issued_ticket_id`
   corresponding to the ticket string. Presenting an entitlement from ticket T1
   when joining with ticket T2 returns `403 FORBIDDEN`.

4. **Cedar policy scopes to both entitlement and share.** Each entitlement's
   Cedar policy uses `principal == Entitlement::"{uuid}"` and
   `resource == Share::"{share_id}"`. Even if a policy were somehow reused, it
   would only authorize access to the specific share it was issued for.

```
Scenario: Alice issues two invites for the same share.

  shareTicket(docId=D1, mode=Read, entitlementCount=1) → T1 + E1
  shareTicket(docId=D1, mode=Read, entitlementCount=1) → 409 CONFLICT
    (same ticket string, Iroh is deterministic in this case)

  Instead, Alice issues one ticket with multiple entitlements:
  shareTicket(docId=D1, mode=Read, entitlementCount=2) → T1 + [E1, E2]

  Bob joins with (T1, E1)  → E1 binds to Bob's nodeId  ✅
  Carol joins with (T1, E2) → E2 binds to Carol's nodeId ✅
  Dave joins with (T1, E1)  → E1 already bound to Bob   ❌
  Dave joins with (T1, E2)  → E2 already bound to Carol  ❌
  Dave forges (T1, E_fake)  → entitlement not found      ❌
```

**Threat model summary:**

| Threat                                        | Mitigation                                                             |
| --------------------------------------------- | ---------------------------------------------------------------------- |
| Peer replays the same ticket                  | Must present a valid, unclaimed entitlement                            |
| Peer intercepts another peer's entitlement ID | Entitlement binds to first claimer's `nodeId`; second peer is rejected |
| Peer uses entitlement from a different ticket | `issued_ticket_id` binding check returns 403                           |
| Peer brute-forces entitlement IDs             | UUIDs (128-bit random); ~$3.4 \times 10^{38}$ possibilities            |
| Ticket string duplicates across invocations   | UNIQUE constraint prevents duplicate ticket rows                       |
| Revoked ticket reuse                          | Ticket status check + cascade revocation of all entitlements           |

### Relationship to Iroh Tickets

Iroh tickets remain the **transport bootstrap** mechanism. They contain
everything needed to establish a QUIC connection to the share owner. Entitlements
are the **authorization** mechanism — they control who is allowed to access the
share's content once connected. This separation means:

- Ticket reuse across peers is safe (each peer needs their own entitlement).
- Revoking an entitlement blocks access without invalidating the transport ticket.
- Multi-invite scenarios are handled by issuing multiple entitlements per ticket.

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

**Solution:** Alice generates a `DocTicket` via `shareTicket` (which also creates entitlements) and sends it out-of-band. The ticket + entitlement ID contain everything Bob needs to connect and authorize.

### Out-of-Band Exchange Methods

| Method                      | Security                       | Convenience | Best For                      |
| --------------------------- | ------------------------------ | ----------- | ----------------------------- |
| **QR Code (in person)**     | ✅ High (visual)               | ✅ Easy     | New friend, photo sharing     |
| **Signal/WhatsApp**         | ✅ High (E2E encrypted)        | ✅ Easy     | Existing contact              |
| **PGP Email**               | ✅ High (signed)               | ⚠️ Complex  | Key infrastructure users      |
| **Print on paper**          | ✅ Very High                   | ⚠️ Low      | Paranoid setup, offline-first |
| **Phone call (read aloud)** | ✅ Medium (voice verification) | ⚠️ Tedious  | Emergency access              |

### Discovery of Alice's Node ID

Alice's `NodeId` is NOT secret — it is her cryptographic public key. Knowing it doesn't reveal her IP, content, or documents. It's equivalent to knowing someone's PGP fingerprint. Bob learns it from the ticket.

### Preventing MITM During Bootstrap

The `DocTicket` is internally signed / capability-bound. An attacker who intercepts the ticket and modifies it will produce an invalid capability that Alice will reject when Bob's node presents it. An attacker who creates a fresh ticket with their own node ID gives Bob access to the attacker's content — not useful.

---

## Currently Implemented: `after_handshake` Whitelist

`auth.rs` installs an `EndpointHooks` implementation. After every incoming TLS handshake on managed ALPNs (iroh-docs, iroh-blobs, iroh-gossip), the remote peer's `EndpointId` is checked against an in-memory whitelist. Unknown peers are **always rejected** — the only way to admit a peer is via the ticket-join flow (`shareJoin` with a valid entitlement).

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

### Per-Space Author Privacy

Iroh-docs entries expose their `AuthorId` to peers who can read a Space. Using
one node-wide default author for every Space would let a peer with access to
multiple Spaces correlate writes across those Spaces and infer that they came
from the same local node.

Kinhive prevents that correlation by creating a fresh iroh-docs `AuthorId`
for each Space and storing the mapping locally in the mirror-state SQLite
database. All local writes for that Space, including metadata entries and file
watcher updates, resolve the Space's stored author before writing. Missing
author mappings are treated as errors rather than falling back to the node's
default author.

This means `AuthorId`s are scoped to a Space: a peer may see that one local
author wrote multiple entries within a Space, but cannot link that author to the
same user's writes in another Space by comparing iroh-docs author identifiers.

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

| Property                             | Status                         |
| ------------------------------------ | ------------------------------ |
| Ed25519 peer identity via TLS        | ✅ Implemented (iroh built-in) |
| Whitelist enforcement post-handshake | ✅ Implemented (`auth.rs`)     |
| Per-Space AuthorId privacy           | ✅ Implemented                 |

---

## Future Enhancement: In-Handshake Authentication

> This section describes a **potential future direction** that is not achievable
> with current library versions and would require upstream changes.

The ideal flow would embed an authentication token _inside the TLS handshake
messages themselves_, so the server can reject unknown peers before the handshake
completes — consuming zero server resources for untrusted peers.

**Two ways this could work:**

### Option A: Custom TLS Extension

A custom TLS `ClientHello` extension carries a signed capability token. The server
reads it during handshake and aborts (`handshake_failure` alert) before any
application data is exchanged.

**Why this isn't available today:** `rustls` (the TLS library used by iroh) does
not support custom TLS extensions and has explicitly stated this is a non-goal:

> _"OpenSSL allows an application to add arbitrary TLS extensions … We don't
> support this."_ — `rustls` source, `manual/features.rs`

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
