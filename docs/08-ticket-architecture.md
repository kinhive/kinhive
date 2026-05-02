# Ticket Architecture

This document describes the ticket-based connection model, how iroh-docs `DocTicket`s work with Cedar entitlements, and evaluated alternatives.

## Current Design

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

### What a DocTicket Contains

- `NamespaceId` — which document to sync
- `Capability::Read(key)` or `Capability::Write(key)` — cryptographic access level
- `Vec<NodeAddr>` — how to reach the owner (direct IPs + relay URLs)

### What Cedar Entitlements Add

- Per-claim authorization (max uses, expiry, grantee binding)
- Revocability independent of the ticket
- Audit trail (which entitlement granted which peer)

### Why Both Are Needed

Tickets and entitlements complement each other:

- **Tickets** = transport-layer bootstrap (how to connect + what document)
- **Entitlements** = application-layer authorization (who can join, how many times, when it expires)
- **Cedar policies** = declarative rules engine (evaluates constraints at join time)

Tickets without entitlements would be bearer tokens (anyone with the string gets access). Entitlements without tickets would have no way to deliver the cryptographic capability. Together they provide:

- Revocable, auditable access grants
- Per-claim binding (one entitlement = one peer)
- Time-based and usage-based constraints
- Defence-in-depth (Cedar eval + AuthHook whitelist + peer grant store)

## Read vs Write Tickets

`share_ticket` generates either Read or Write mode tickets via `doc.share(mode)`:

- **Write ticket:** Joiner can modify the document (add/edit file manifest entries). Needed for bidirectional sync.
- **Read ticket:** Joiner can only read the manifest. Needed for one-way mirror (backup consumer).

Both modes are needed — Write for bidirectional sync, Read for one-way mirroring.

## Evaluated Alternative: Raw NodeAddr + Direct Connect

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

### Why It Was Rejected

- **No iroh-docs support:** `doc.import(ticket)` is the only supported way to join a document — capability key material must be delivered via ticket.
- **Would require forking iroh-docs** to accept raw capability injection (fragile, upgrade risk) or building a parallel document management layer.
- **More custom protocol code** to replicate what iroh-docs tickets already provide.

## Related

- Connection security model: [03-connection-security.md](03-connection-security.md)
- Content sharing design: [01-content-sharing.md](01-content-sharing.md)
