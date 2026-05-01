# Ticket Architecture: Current Design & Alternatives

## Context
The app uses iroh-docs `DocTicket`s to bootstrap connections between peers. Each DocTicket bundles a document namespace ID, cryptographic capability (Read or Write), and the owner's `NodeAddr` (with relay URLs). The question: are tickets necessary, or could raw `NodeAddr` + direct connect achieve the same goal?

## How It Works Today

```mermaid
sequenceDiagram
    participant Owner
    participant Joiner
    Owner->>Owner: share_ticket() → iroh doc.share(mode)
    Owner->>Owner: Generate Cedar entitlements (N claims)
    Owner-->>Joiner: Out-of-band: ticket string + entitlement ID
    Joiner->>Owner: QUIC connect (using NodeAddr from ticket)
    Joiner->>Owner: EntitlementClaim ALPN → validate + bind
    Owner->>Owner: Whitelist joiner, record peer grant
    Joiner->>Joiner: iroh doc.import(ticket) → sync starts
```

**What a DocTicket contains:**
- `NamespaceId` — which document to sync
- `Capability::Read(key)` or `Capability::Write(key)` — cryptographic access level
- `Vec<NodeAddr>` — how to reach the owner (direct IPs + relay URLs)

**What Cedar entitlements add on top:**
- Per-claim authorization (max uses, expiry, grantee binding)
- Revocability independent of the ticket
- Audit trail (which entitlement granted which peer)

## Do You Need Read AND Write Tickets?

**Currently:** `share_ticket` generates either Read or Write mode tickets via `doc.share(mode)`. The mode controls:
1. **iroh-docs layer:** Read capability = can sync document state but cannot write entries. Write = full CRDT participation.
2. **Your app layer:** The `mode` field on `issued_tickets` is stored and displayed, but Cedar policies don't distinguish Read vs Write — they only gate the `Join` action.

**Observation:** Since your app uses iroh-docs as a metadata registry (file manifest) and does actual file sync via blob pulls + reconciler, the Read/Write distinction at the iroh-docs layer means:
- **Write ticket:** Joiner can modify the document (add/edit file manifest entries). Needed for bidirectional sync.
- **Read ticket:** Joiner can only read the manifest. Needed for one-way mirror (backup consumer).

**Verdict:** You likely need both modes, but only if you actually want bidirectional sync. If your current use case is "owner publishes files, joiner mirrors them," Read-only is sufficient.

## Alternative: Raw NodeAddr + Direct Connect

### How It Would Work

```mermaid
sequenceDiagram
    participant Owner
    participant Joiner
    Owner-->>Joiner: Out-of-band: NodeAddr (nodeId + relay URL)
    Joiner->>Owner: QUIC connect (raw NodeAddr)
    Joiner->>Owner: Custom ALPN: "request access to share X"
    Owner->>Owner: Evaluate Cedar policy, create peer grant
    Owner->>Joiner: Response: document namespace + capability key
    Joiner->>Joiner: Construct doc locally, start sync
```

### Pros
- **Simpler mental model** — no ticket string to manage, just "connect to this node"
- **Reusable connection** — one NodeAddr grants access to request any share, not just one
- **No ticket-per-share overhead** — a single connection can negotiate multiple shares
- **Relay works the same** — NodeAddr already contains relay URLs; iroh handles fallback automatically
- **Better for "add friend" UX** — exchange node IDs once, then manage permissions server-side

### Cons
- **Loses iroh-docs bootstrap** — `doc.import(ticket)` is the canonical way to join a document. Without a ticket, you'd need to manually construct document state and inject the capability key, which is unsupported by the iroh-docs public API.
- **Capability key delivery** — you must build a custom protocol to securely deliver the `NamespaceCapability` key material. Tickets embed this cryptographically; without them, you need your own secure channel (the QUIC connection provides this, but you'd need a custom ALPN handler).
- **No offline sharing** — tickets are self-contained strings that work without the owner being online at generation time (the joiner just needs the owner to be online at join time). With raw NodeAddr, the owner must be online for both the initial connection AND the capability exchange.
- **More custom protocol code** — you'd implement what iroh-docs tickets already provide.

### Verdict
**Not recommended as a full replacement.** iroh-docs' `doc.import(ticket)` is the only supported way to join a document — the capability key material must be delivered via ticket. You'd have to either:
1. Fork/extend iroh-docs to accept raw capability injection (fragile, upgrade risk)
2. Build a parallel document management layer (defeats the purpose of using iroh-docs)

## Recommended Alternative: Hybrid Approach

Instead of replacing tickets, **minimize user-facing ticket complexity** while keeping them internally:

```mermaid
flowchart LR
    A[Owner shares NodeAddr] --> B[Joiner connects via QUIC]
    B --> C[Custom ALPN: Request share list]
    C --> D[Owner returns available shares]
    D --> E[Joiner picks a share]
    E --> F[Owner generates ticket + entitlement internally]
    F --> G[Owner sends ticket over QUIC stream]
    G --> H[Joiner calls doc.import locally]
```

### Implementation sketch
1. **Connection phase:** Joiner connects using owner's `NodeAddr` (with relay support)
2. **Discovery phase:** Custom ALPN protocol lets joiner browse available shares
3. **Grant phase:** Owner generates a ticket + entitlement programmatically (no user-facing ticket string)
4. **Import phase:** Ticket delivered over the secure QUIC stream → `doc.import()` 

### Pros
- Tickets still work under the hood (no iroh-docs API gymnastics)
- User never sees or copies ticket strings
- Cedar entitlements still control authorization
- Relay connections work transparently
- Single NodeAddr exchange enables access to all shares

### Cons
- More protocol code (custom ALPN for discovery + ticket delivery)
- Owner must be online during join (can't do async ticket sharing)

## Tickets + Cedar Entitlements Compatibility

**They complement each other well:**
- Tickets = transport-layer bootstrap (how to connect + what document)
- Entitlements = application-layer authorization (who can join, how many times, when it expires)
- Cedar policies = declarative rules engine (evaluates constraints at join time)

**The separation is correct.** Tickets without entitlements would be bearer tokens (anyone with the string gets access). Entitlements without tickets would have no way to deliver the cryptographic capability. Together, they provide:
- Revocable, auditable access grants
- Per-claim binding (one entitlement = one peer)
- Time-based and usage-based constraints
- Defence-in-depth (Cedar eval + AuthHook whitelist + peer grant store)

## Decision Required

| If your goal is... | Recommendation |
|---|---|
| Share files with known friends | Hybrid approach (NodeAddr exchange → internal tickets) |
| Share files via link/QR code | Keep current ticket strings (they're self-contained) |
| Both use cases | Keep tickets for async sharing, add hybrid for direct connections |
