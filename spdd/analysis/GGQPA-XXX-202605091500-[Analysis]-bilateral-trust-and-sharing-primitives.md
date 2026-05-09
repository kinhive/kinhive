# Analysis — Bilateral Trust Model and Protocol-Layer Sharing Primitives

| Field  | Value                                                                 |
| ------ | --------------------------------------------------------------------- |
| ID     | GGQPA-XXX-202605091500-[Analysis]-bilateral-trust-and-sharing-primitives |
| Story  | Supersedes portions of Story 13, informs Stories 14, 17              |
| Status | Active analysis                                                       |
| Author | Sisyphus                                                              |

---

## Questions

1. Are Iroh DocTickets the right sharing primitive long-term, given that the "owner" concept should be transparent to joiners and multi-source sync makes any peer a potential content source?
2. How should peer discovery work in multi-source sync while preserving privacy (bilateral trust, per-space granularity)?
3. Can the sharing model be designed as a reusable protocol layer independent of the application?

## Current Model vs Desired Model

### Current model (ticket-centric, owner-centric)

```
Owner creates doc → generates deterministic ticket → attaches entitlements
→ Recipient claims entitlement → gets access to owner's doc
```

**Problems identified:**
- Ticket is deterministic per (doc, mode, owner_node) — cannot issue distinct invites
- "Owner" is embedded in the ticket — recipients know exactly who created the content
- `Claimed` / `Expired` states block re-sharing without revocation cascade
- Peer discovery is non-existent — peers only know the owner
- Trust is global (all-or-nothing), not per-space

### Desired model (content-centric, bilateral trust)

```
Peer has content → decides independently whether to share it
→ Recipient sees sharing peer as "their source" (not the original creator)
→ Recipient discovers other sources only through mutual trust
→ Each peer controls what they share, per-space
```

**Key principles:**
1. **Source independence**: Each peer who holds content decides independently whether to serve it. No "original owner" concept visible to recipients.
2. **Bilateral trust for discovery**: Peer A learns about Peer B only if both A trusts B AND B trusts A, and only for spaces where both have explicitly opted in.
3. **Per-space trust granularity**: Bob can allow Carol to sync Space X from him but not Space Y, even if Bob holds both.
4. **Content-addressed retrieval**: Any trusted peer with the right content hash can serve it — no need to know who originally authored it.

## Analysis: Should We Keep Iroh Tickets?

### What Iroh DocTickets actually provide

| Capability | Provided by DocTicket | Needed long-term? |
|---|---|---|
| Document identity (NamespaceId) | Yes | Yes — but can be communicated separately |
| Cryptographic capability (Read/Write key) | Yes | Yes — fundamental to iroh-docs |
| Node addresses of issuer | Yes | **No** — any trusted peer could provide these |
| Deterministic per (doc, mode, node) | Yes | **Harmful** — prevents distinct invitations |

### Recommendation: Decouple invitation from transport

**Keep iroh DocTickets as a transport/sync primitive** but **introduce a higher-level "Space Invite" as the user-facing sharing unit**.

A Space Invite would be:

```
SpaceInvite {
    space_id: NamespaceId,          // Which content
    capability: Read | Write,        // What access
    entitlement_id: String,          // Authorization token
    source_nodes: Vec<NodeAddr>,     // Where to connect (the inviting peer, not necessarily the "owner")
}
```

**Why this helps:**
- `source_nodes` points to the peer sharing with you, not the original creator
- The same Space can have different invites from different sources
- Entitlement binding still works (first-claimer-wins per entitlement)
- Under the hood, the app constructs a DocTicket from (space_id, capability) + resolves source_nodes dynamically

**What changes:**
- The invite string no longer IS an Iroh ticket — it's an app-level construct that wraps the information needed to construct one
- The app generates the DocTicket at join time from the invite data + live node resolution
- Tickets become an internal transport detail, not a user-facing concept

### Impact on current code

The current `EntitlementClaimHandler` ALPN protocol already does most of this:
1. Joiner connects to source peer with (ticket_string, entitlement_id)
2. Source validates entitlement, returns (share_id, capability)
3. Joiner constructs iroh doc import from the response

The change would be: instead of embedding the raw DocTicket in the invite, embed (space_id, capability_key, source_node_addr, entitlement_id). The source peer constructs the DocTicket internally when validating the claim.

## Bilateral Trust for Multi-Source Discovery

### Problem

When Alice shares Space X with Bob and Carol:
- Bob and Carol both sync from Alice
- Bob has content Carol needs (Alice is offline)
- Carol doesn't know Bob exists
- How does Carol discover Bob? Under what conditions?

### Proposed: Per-Space Trust Matrix

```
TrustGrant {
    granter_node_id: NodeId,     // Who grants trust
    grantee_node_id: NodeId,     // Who receives trust
    space_id: NamespaceId,       // For which space
    capabilities: TrustCaps,     // What's allowed
}

TrustCaps {
    can_discover: bool,          // Grantee can learn about granter's existence on this space
    can_sync_from: bool,         // Grantee can download content from granter for this space
    can_announce_to: bool,       // Granter will announce new content availability to grantee
}
```

### Trust revelation rules

**Carol discovers Bob only when ALL of these hold:**

1. **Bob trusts Carol for Space X** — Bob has issued `TrustGrant { granter: Bob, grantee: Carol, space: X, can_discover: true }`
2. **Carol trusts Bob for Space X** — Carol has issued `TrustGrant { granter: Carol, grantee: Bob, space: X, can_discover: true }`
3. **Both hold content for Space X** — verified by Space membership

**Why bilateral:** Unilateral trust would let Alice reveal Bob's existence to Carol without Bob's consent. Bilateral ensures Bob explicitly opts in to being discoverable by Carol on that space.

### How trust grants propagate

Alice (the original sharer) could:
1. When Carol joins, tell Carol: "Bob also has this content, here's Bob's node_id" — **only if Bob has opted in to discovery**
2. Alternatively, Bob announces his presence for Space X to peers he trusts — Carol sees the announcement only if she also trusts Bob

**Option B (announcement-based) is preferable** because it doesn't require Alice to broker introductions — each peer is responsible for their own visibility.

### Per-space granularity example

Bob subscribes to Alice's Spaces X, Y, and Z. Carol joins Space X.

| Bob's trust config | Effect |
|---|---|
| `TrustGrant { grantee: Carol, space: X, can_sync_from: true }` | Carol can sync Space X from Bob |
| No grant for Space Y | Carol doesn't know Bob has Space Y |
| `TrustGrant { grantee: Carol, space: Z, can_discover: true, can_sync_from: false }` | Carol knows Bob has Space Z but can't download from him |

### Event-sourced trust state

```rust
enum TrustEvent {
    SpaceTrustGranted {
        granter_node_id: String,
        grantee_node_id: String,
        space_id: String,
        capabilities: TrustCaps,
    },
    SpaceTrustRevoked {
        granter_node_id: String,
        grantee_node_id: String,
        space_id: String,
    },
    SpaceTrustUpdated {
        granter_node_id: String,
        grantee_node_id: String,
        space_id: String,
        capabilities: TrustCaps,
    },
}
```

## Protocol Independence

### Layer separation

```
┌────────────────────────────────────┐
│  Application Layer                 │  ← Your app (UI, activity, storage)
├────────────────────────────────────┤
│  Protocol Layer                    │  ← Reusable, spec'd independently
│  • Space identity & membership     │
│  • Bilateral trust & discovery     │
│  • Entitlement-based access ctrl   │
│  • Content-addressed retrieval     │
│  • Provider announcement           │
├────────────────────────────────────┤
│  Transport Layer (Iroh)            │  ← CRDT docs, blobs, QUIC, TLS
│  • iroh-docs (document sync)       │
│  • iroh-blobs (content transfer)   │
│  • iroh-gossip (announcements)     │
│  • Endpoint (peer connections)     │
└────────────────────────────────────┘
```

The **Protocol Layer** is what should be extracted as an independent artifact:
- Defines Space, Trust, Invite, Provider abstractions
- Specifies ALPN protocols for entitlement claim, trust negotiation, provider announcement
- Content-addressed: any peer with the right hash can serve (verified by BLAKE3)
- Transport-agnostic in spec (Iroh is the reference implementation, but the protocol could theoretically run over other transports)

### What belongs in the protocol vs the application

| Concept | Protocol | Application |
|---|---|---|
| Space identity (NamespaceId) | ✓ | |
| Bilateral trust grants | ✓ | |
| Entitlement lifecycle | ✓ | |
| Content provider discovery | ✓ | |
| ALPN claim/trust protocols | ✓ | |
| UI, tabs, modals | | ✓ |
| Activity log, notifications | | ✓ |
| File system watching | | ✓ |
| Storage quotas (backup) | Enforcement hooks | Policy UI |

## Impact on Existing Stories

### Story 13 (Ticket Re-Sharing) — Reframe

The immediate fix (additive entitlements on existing tickets) remains valid as a **tactical improvement**. The strategic direction is to evolve toward Space Invites where:
- Each sharing peer creates their own invite (not re-using the original owner's ticket)
- Entitlements are still the access control primitive
- The "re-sharing" problem disappears because each peer is an independent source

### Story 14 (Multi-Source Sync) — Augment with trust

Stage 2 (Content Provider Registry) should incorporate bilateral trust:
- Registry tracks which peers have content AND which peers trust each other for which spaces
- Provider queries filter by mutual trust before returning peer lists

### Story 17 (Backup Space) — Aligned

The protocol layer naturally supports backup: a storage provider is just a peer with `can_sync_from: true` trust and content availability, without authorship.

## Risks

| Risk | Severity | Mitigation |
|---|---|---|
| Bilateral trust negotiation adds latency to peer discovery | Medium | Cache trust state; announce asynchronously |
| Per-space trust matrix grows with N peers × M spaces | Low | Sparse representation; most peers share few spaces |
| Protocol extraction delays application features | Medium | Build protocol concepts inside the app first, extract later |
| Iroh API changes break protocol layer | Medium | Isolate behind trait boundaries now |

## Recommended Sequencing

1. **Now**: Implement Story 13 tactical fix (additive entitlements) — unblocks re-sharing immediately
2. **Next**: Implement per-space trust model (replace global `trusted: bool` with `TrustGrant` events)
3. **Then**: Introduce Space Invite as user-facing primitive (wrapping but hiding DocTicket)
4. **Later**: Extract protocol layer as independent crate/spec when the abstractions stabilize
5. **Eventually**: Generalize protocol above Iroh transport (spec defines behavior, Iroh is reference impl)
