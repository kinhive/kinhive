# Analysis — Bilateral Trust Model and Protocol-Layer Sharing Primitives

| Field  | Value                                                                    |
| ------ | ------------------------------------------------------------------------ |
| ID     | GGQPA-XXX-202605091500-[Analysis]-bilateral-trust-and-sharing-primitives |
| Story  | Supersedes portions of Story 13, informs Stories 14, 17                  |
| Status | Active analysis                                                          |
| Author | Sisyphus                                                                 |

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
2. **Directional trust for discovery**: Peer A discovers Peer B when **B has granted A discoverability** for that space. Trust is directional, not bilateral — a peer can make itself discoverable to another peer without requiring that peer to reciprocate. This supports the scenario where Bob wants Carol to be able to find and sync from him, even if Carol hasn't explicitly trusted Bob (Carol may not even know Bob exists yet). Sync capability (`can_sync_from`) is separate from discoverability — Bob can be discoverable by Carol without Carol being discoverable by Bob.
3. **Per-space trust granularity**: Bob can allow Carol to sync Space X from him but not Space Y, even if Bob holds both.
4. **Content-addressed retrieval**: Any trusted peer with the right content hash can serve it — no need to know who originally authored it.

## Analysis: Should We Keep Iroh Tickets?

### What Iroh DocTickets actually provide

| Capability                                | Provided by DocTicket | Needed long-term?                             |
| ----------------------------------------- | --------------------- | --------------------------------------------- |
| Document identity (NamespaceId)           | Yes                   | Yes — but can be communicated separately      |
| Cryptographic capability (Read/Write key) | Yes                   | Yes — fundamental to iroh-docs                |
| Node addresses of issuer                  | Yes                   | **No** — any trusted peer could provide these |
| Deterministic per (doc, mode, node)       | Yes                   | **Harmful** — prevents distinct invitations   |

### Recommendation: Decouple invitation from transport

**Keep iroh DocTickets as a transport/sync primitive** but **introduce a higher-level "Space Invite" as the user-facing sharing unit**.

A Space Invite would be:

```
SpaceInvite {
    space_id: NamespaceId,          // Which content
    capability: ReadOnly,            // Access is always read-only (see below)
    entitlement_id: String,          // Authorization token
    source_nodes: Vec<NodeAddr>,     // Where to connect (the inviting peer, not necessarily the "owner")
}
```

### Why Space Invites are always read-only

In Iroh's DocTicket model, `Read` vs `Write` capability determines whether the recipient gets the document's secret key (Write) or only a read capability. For the Space Invite model:

- **All invites grant read-only access.** The recipient can sync content FROM the source but cannot author new entries in the underlying iroh-doc.
- **Write access is a separate, explicit grant** — if Bob wants Carol to be able to add content to Space X, that's a distinct capability (`can_author`) in the trust model, not embedded in the invite itself.
- This aligns with the torrenting analogy: downloading content doesn't grant upload/authoring rights.
- It simplifies the invite model: no mode decision needed at invite time.
- Write capability delegation (content authoring by non-owners) remains in Scope Out for future consideration.

**Why this helps:**

- `source_nodes` points to the peer sharing with you, not the original creator
- The same Space can have different invites from different sources
- Entitlement binding still works (first-claimer-wins per entitlement)
- Under the hood, the app constructs a DocTicket from (space_id, ReadOnly) + resolves source_nodes dynamically
- No mode decision at invite time reduces complexity

**What changes:**

- The invite string no longer IS an Iroh ticket — it's an app-level construct that wraps the information needed to construct one
- The app generates the DocTicket at join time from the invite data + live node resolution
- Tickets become an internal transport detail, not a user-facing concept
- All invites are read-only; write capability is a separate trust-layer concern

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

**Carol discovers Bob when:**

1. **Bob has granted discoverability to Carol for Space X** — Bob has issued `TrustGrant { granter: Bob, grantee: Carol, space: X, can_discover: true }`
2. **Bob holds content for Space X** — verified by Space membership

**Why directional (not bilateral):** Bilateral trust would prevent a useful scenario: Bob wants to be a source for Carol on Space X, but Carol hasn't set up any trust configuration yet (she may not even know Bob exists). With directional trust, Bob unilaterally opts in to being discoverable by Carol — Carol just needs to accept the connection. Carol's own `can_discover` grants control who can discover _her_, independently.

**Privacy guarantee:** A peer is never discoverable unless they explicitly grant discoverability. Alice cannot reveal Bob to Carol — only Bob can make himself visible to Carol by issuing a trust grant.

### How trust grants propagate

Alice (the original sharer) could:

1. When Carol joins, tell Carol: "Bob also has this content, here's Bob's node_id" — **only if Bob has opted in to discovery**
2. Alternatively, Bob announces his presence for Space X to peers he trusts — Carol sees the announcement only if she also trusts Bob

**Option B (announcement-based) is preferable** because it doesn't require Alice to broker introductions — each peer is responsible for their own visibility.

**Announcement scoping:** Announcements are NOT broadcast unconditionally. Each announcement is scoped to a `(space, peer)` pair:

- Bob announces presence on Space X only to peers he has explicitly granted `can_announce_to` for that space
- This means Bob can announce Space X to Carol but not to Dave, even if both are connected
- Announcements respect the same `TrustGrant` model — `can_announce_to` is a per-space, per-peer capability
- A peer with no `can_announce_to` grants for a space is completely silent about that space

### Per-space granularity example

Bob subscribes to Alice's Spaces X, Y, and Z. Carol joins Space X.

| Bob's trust config                                                                  | Effect                                                  |
| ----------------------------------------------------------------------------------- | ------------------------------------------------------- |
| `TrustGrant { grantee: Carol, space: X, can_sync_from: true }`                      | Carol can sync Space X from Bob                         |
| No grant for Space Y                                                                | Carol doesn't know Bob has Space Y                      |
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

| Concept                      | Protocol          | Application |
| ---------------------------- | ----------------- | ----------- |
| Space identity (NamespaceId) | ✓                 |             |
| Bilateral trust grants       | ✓                 |             |
| Entitlement lifecycle        | ✓                 |             |
| Content provider discovery   | ✓                 |             |
| ALPN claim/trust protocols   | ✓                 |             |
| UI, tabs, modals             |                   | ✓           |
| Activity log, notifications  |                   | ✓           |
| File system watching         |                   | ✓           |
| Storage quotas (backup)      | Enforcement hooks | Policy UI   |

## Impact on Existing Stories

### Story 13 (Ticket Re-Sharing) — Reframe

The immediate fix (additive entitlements on existing tickets) remains valid as a **tactical improvement**. The strategic direction is to evolve toward Space Invites where:

- Each sharing peer creates their own invite (not re-using the original owner's ticket)
- Entitlements are still the access control primitive
- The "re-sharing" problem disappears because each peer is an independent source

### Story 14 (Multi-Source Sync) — Augment with trust

Stage 2 (Bilateral Per-Space Trust, now split to Story 18) should incorporate directional trust:

- Registry tracks which peers have content AND which peers have granted discoverability/sync for which spaces
- Provider queries filter by trust grants before returning peer lists
- Announcements scoped to `(space, peer)` pairs with `can_announce_to` grants

### Story 17 (Backup Space) — Aligned

The protocol layer naturally supports backup: a storage provider is just a peer with `can_sync_from: true` trust and content availability, without authorship.

## Risks

| Risk                                                       | Severity | Mitigation                                                                                     |
| ---------------------------------------------------------- | -------- | ---------------------------------------------------------------------------------------------- |
| Bilateral trust negotiation adds latency to peer discovery | Medium   | Cache trust state; announce asynchronously; directional model reduces round-trips vs bilateral |
| Per-space trust matrix grows with N peers × M spaces       | Low      | Sparse representation; most peers share few spaces                                             |
| Protocol extraction delays application features            | Medium   | Build protocol concepts inside the app first, extract later                                    |
| Iroh API changes break protocol layer                      | Medium   | Isolate behind trait boundaries now                                                            |

## Recommended Sequencing

1. **Now**: Implement Story 13 tactical fix (additive entitlements) — unblocks re-sharing immediately
2. **Next**: Implement per-space directional trust model (replace global `trusted: bool` with `TrustGrant` events) — now Story 18
3. **Then**: Introduce Space Invite as user-facing primitive (wrapping but hiding DocTicket)
4. **Later**: Extract protocol layer as independent crate/spec when the abstractions stabilize
5. **Eventually**: Generalize protocol above Iroh transport (spec defines behavior, Iroh is reference impl)
