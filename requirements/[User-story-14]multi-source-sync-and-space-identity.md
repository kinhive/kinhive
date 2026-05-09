# User Story 14: Multi-Source Sync and Space Identity Model

## Status

- State: Proposed
- Readiness: Strategic analysis complete, needs SPDD full cycle per stage
- Priority: Medium (foundational architecture)
- References:
  - `spdd/analysis/GGQPA-XXX-202605031500-[Analysis]-project-assessment-and-trusted-peer-design.md`
  - `spdd/analysis/GGQPA-XXX-202605031600-[Analysis]-v2-package-identity-auth-stack-repo-structure.md`
  - `spdd/analysis/GGQPA-XXX-202605091500-[Analysis]-bilateral-trust-and-sharing-primitives.md`

## Problem

Currently, content can only flow from a single owner to readers. If the owner goes offline, no sync occurs — even if two readers have partial content that could serve each other. The system also lacks a formal "Space" identity concept that would unify sharing, backup, and multi-source sync under one abstraction.

## Business Value

1. **Resilience**: Peers can sync from any available source, not just the owner.
2. **Performance**: Large files download faster when served by multiple peers in parallel.
3. **Offline tolerance**: Owner going offline doesn't block sync between peers who already have content.
4. **Foundation for backup**: A Space identity model is prerequisite for the backup-space feature (storage providers serving content they don't author).

## Architecture Context

### Why no DHT is needed

This is an invitation-only system (no global discovery). Multi-source sync uses a **local content provider registry** tracking which already-connected peers have which content hashes. No global discovery protocol required.

### iroh-docs NamespaceId as Space identity

- `NamespaceId` is already the immutable identity for a document (from Ed25519 keypair)
- BLAKE3 entry hashes provide content verification (any peer serving the same hash provides the same content)
- The set of peers with capability forms the "swarm" for that Space
- iroh-blobs already supports content-addressed retrieval from any peer

### Key insight

iroh-docs 0.98 already syncs document metadata (entry keys, hashes, sizes) to all peers with capability. What's missing is the ability to **fetch blob content from non-owner peers** who already have it.

## Stages

This is a large, foundational change. Each stage is independently valuable and should go through full SPDD cycle before implementation.

---

### Stage 1: Space Domain Concept (small, prerequisite)

**Goal**: Formalize "Space" as the domain term for a mutable, access-controlled content unit.

- Introduce `Space` struct wrapping `(NamespaceId, name, created_at, owner_node_id)`
- Replace "share" terminology in internal domain layer with "Space" where it refers to the document-level concept
- Keep "share" in user-facing UI (per UI terminology conventions)
- Update `specs/space-identity.md` to reflect the formal Space model
- No sync behavior changes — pure domain modeling

**Acceptance**: `Space` struct exists in `src/domain/`; internal code uses Space; UI unchanged.

---

### Stage 2: Bilateral Per-Space Trust Model (medium, security prerequisite)

**Goal**: Replace global `trusted: bool` with per-space, bilateral trust grants.

Current trust is a single boolean per peer. Multi-source sync requires peers to control **which content they serve to whom**, at space granularity.

- New domain type: `TrustGrant { granter, grantee, space_id, capabilities }` where capabilities include `can_discover`, `can_sync_from`, `can_announce_to`
- Event-sourced: `TrustEvent::SpaceTrustGranted`, `SpaceTrustRevoked`, `SpaceTrustUpdated`
- **Bilateral rule**: Peer A discovers Peer B on Space X only when BOTH `A→B` and `B→A` trust grants exist for that space
- Trust negotiation ALPN protocol: peers exchange trust intents on connection
- Migrate existing global trust to per-space grants (backward-compatible: if global trust exists, treat as trust for all shared spaces)

**Acceptance**: Per-space trust grants event-sourced; bilateral discovery rule enforced; existing global trust migrated; peers without mutual trust cannot discover each other.

---

### Stage 3: Content Provider Registry (medium, core infrastructure)

**Goal**: Track which connected peers have which content hashes, filtered by bilateral trust.

- New `ContentProviderRegistry`: `HashMap<blake3::Hash, Vec<NodeId>>`
- Populate from iroh-docs entry metadata: when a peer syncs document entries, record that peer as a provider for each entry's content hash
- Expose `providers_for(hash) → Vec<NodeId>` query, **filtered by bilateral trust** — only return peers where mutual per-space trust exists
- No download behavior changes yet — registry is observability-only
- Add metrics/logging for provider availability

**Acceptance**: Registry populated during sync; provider counts visible in logs; no download path changes.

---

### Stage 4: Multi-Source Blob Retrieval (large, core feature)

**Goal**: Download blob content from the nearest/fastest available peer, not just the owner.

- When `ReadSyncManager` needs to download a blob, query `ContentProviderRegistry` for providers
- Attempt download from closest/fastest provider first (by connection latency or relay hops)
- Fall back to owner if no other provider is available
- Handle provider failures gracefully (remove from registry, try next)
- Verify downloaded content via BLAKE3 hash (content-addressed = tamper-proof)

**Acceptance**: Blob downloads succeed from non-owner peers; owner offline doesn't block sync if another provider has the content; BLAKE3 verification on all downloads.

---

### Stage 5: Provider Announcement Protocol (medium, protocol extension)

**Goal**: Peers announce their content availability to each other.

- Evaluate iroh-gossip for lightweight provider announcements within a Space
- Alternative: piggyback on iroh-docs sync metadata (entries already contain hashes)
- Peers advertise newly-downloaded blobs to other connected peers
- Announcements filtered by bilateral per-space trust — only sent to peers with mutual `can_announce_to` grants

**Acceptance**: New content downloads trigger provider announcements; peers discover providers within seconds of content availability.

---

### Stage 6: Download Scheduling and Prioritization (medium, optimization)

**Goal**: Optimize multi-source downloads for throughput and fairness.

- Parallel chunk downloads from multiple providers (similar to BitTorrent)
- Bandwidth-aware scheduling (don't saturate slow peers)
- Priority queue: user-requested files first, then by recency
- Resume interrupted downloads from any provider
- Progress reporting per-provider for observability

**Acceptance**: Large files download faster with multiple providers; bandwidth distribution is fair; interrupted downloads resume from alternate providers.

## Dependencies

```mermaid
graph LR
    S1[Stage 1: Space Concept] --> S2[Stage 2: Bilateral Trust]
    S2 --> S3[Stage 3: Provider Registry]
    S3 --> S4[Stage 4: Multi-Source Retrieval]
    S4 --> S5[Stage 5: Provider Announcements]
    S4 --> S6[Stage 6: Download Scheduling]
    S5 --> S6
```

- Stages 1–2 can be implemented without changing sync behavior (domain modeling + trust events)
- Stage 3 adds observability but no download path changes
- Stage 4 is the critical behavior change (requires careful testing)
- Stages 5–6 are optimizations on top of Stage 4

## Protocol Independence

The abstractions built in this story (Space identity, bilateral trust, content provider registry, provider announcements) form the core of a **reusable protocol layer** that should eventually be extractable as an independent artifact. Other applications should be able to build on this protocol with Iroh as the reference transport implementation.

Design decisions should favor clean trait boundaries between protocol logic and application-specific concerns (UI, file watching, activity logging). See analysis GGQPA-XXX-202605091500 for the protocol layer architecture.

## Scope Out

- Encrypted blob storage (backup-space concern — separate story)
- Write capability delegation (content authoring by non-owners)
- Global discovery / DHT (invitation-only system)
- Storage quotas (backup-space concern)
- Relay-based anonymization

## Risk Assessment

| Risk                                                    | Severity | Mitigation                                                     |
| ------------------------------------------------------- | -------- | -------------------------------------------------------------- |
| iroh-blobs API may not support multi-provider retrieval | High     | Verify iroh-blobs API in Stage 2 before committing to Stage 3  |
| Content hash mismatch from malicious provider           | Medium   | BLAKE3 verification on all downloads; ban provider on mismatch |
| Provider registry memory growth with large Spaces       | Low      | Evict providers not seen recently; cap registry size           |
| iroh 0.98 API may change in future versions             | Medium   | Pin iroh version; isolate provider logic behind trait boundary |

## SPDD Gate

Each stage requires full SPDD cycle:

- `/spdd-reasons-canvas` before implementation
- Co-commit canvas + code
- `/spdd-code-review` after implementation
