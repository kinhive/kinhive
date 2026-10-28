# User Story 18: Per-Space Directional Trust Model

## Status

- State: Done
- Readiness: Phases 1–4 implemented; backend announcement scoping verified by regression tests; per-space trust UI shipped in `SharePeerList`/`ShareDetails` and exercised by unit tests.
- Priority: High (security prerequisite for multi-source sync)
- SPDD Canvas:
  - Phase 1: `spdd/prompt/GGQPA-018-202605091800-[Canvas]-directional-trust-phase1.md`
  - Phase 2: `spdd/prompt/GGQPA-018-202605112000-[Canvas]-directional-trust-phase2.md`
  - Phase 3+4: `spdd/prompt/GGQPA-018-202605162200-[Canvas]-directional-trust-phase3-4.md`
- Extracted from: Story 14, Stage 2
- References:
  - `spdd/analysis/GGQPA-XXX-202605091500-[Analysis]-bilateral-trust-and-sharing-primitives.md`
  - `spdd/archive/User-story-14/requirements/[User-story-14]multi-source-sync-and-space-identity.md` (depends on Stage 1)

## Problem

Trust is currently a global boolean per peer (`trusted: bool` in `PeerAccessState`). This is insufficient for multi-source sync because:

- Bob can't control which of his spaces Carol can discover or sync from
- Alice can't prevent Carol from discovering Bob's existence — only Bob should control his own visibility
- No granularity between "can see me" vs "can sync from me" vs "I'll announce new content to you"

## Story

As a peer,
I want to control my discoverability and sync permissions per-space and per-peer,
so that I decide exactly who can find me and what content they can access, independently of other peers' decisions.

## Business Value

1. **Privacy**: Peers control their own visibility — no third party can reveal your existence.
2. **Granularity**: Different trust levels per space (discoverable but not syncable, syncable but no announcements, etc.).
3. **Foundation**: Required by Story 14 stages 3–6 (provider registry, multi-source retrieval, announcements).
4. **Protocol layer**: Clean trust primitive for the extractable protocol layer.

## Design: Directional Trust

Trust is **directional, not bilateral**. When Bob grants Carol discoverability on Space X, Carol can find Bob — regardless of whether Carol has granted anything to Bob. This supports the common scenario where a peer wants to be a source for someone who doesn't yet know they exist.

### Domain Types

```rust
struct TrustGrant {
    granter_node_id: NodeId,     // Who grants trust
    grantee_node_id: NodeId,     // Who receives trust
    space_id: NamespaceId,       // For which space
    capabilities: TrustCaps,     // What's allowed
}

struct TrustCaps {
    can_discover: bool,          // Grantee can learn about granter's existence on this space
    can_sync_from: bool,         // Grantee can download content from granter for this space
    can_announce_to: bool,       // Granter will announce new content availability to grantee
}
```

### Discovery rule

Carol discovers Bob on Space X when:

1. Bob has issued `TrustGrant { granter: Bob, grantee: Carol, space: X, can_discover: true }`
2. Bob holds content for Space X

That's it. Carol doesn't need to have granted anything to Bob. Privacy is preserved because only Bob can make himself visible — Alice cannot reveal Bob to Carol.

### Announcement scoping

Announcements are scoped to `(space, peer)` pairs:

- Bob announces Space X presence only to peers with `can_announce_to` grants for that space
- A peer with no `can_announce_to` grants for a space is completely silent about it

### Event-sourced state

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

## Phases

### Phase 1: Domain model and events

- Add `TrustGrant`, `TrustCaps` to `src/domain/`
- Add `TrustEvent` variants to the event system
- Implement `TrustReducer`: `(TrustState, TrustEvent) → (TrustState, Effects)`
- Projection cache: `trust_state_cache` table
- Trust query API: `grants_for(granter, space) → Vec<TrustGrant>`, `is_discoverable_by(granter, grantee, space) → bool`

### Phase 2: Migration from global trust

- Migrate existing `trusted: bool` to per-space grants
- Backward compatibility: if global trust existed, generate `TrustGrant` for all spaces shared with that peer
- Deprecate `PeerAccessState.trusted` field
- Existing Cedar policies continue to work during migration

### Phase 3: Trust negotiation protocol

- ALPN protocol for peers to exchange trust capabilities on connection
- Peers announce their grants to each other: "I've granted you `can_discover` on spaces X, Y"
- Recipients store received grants and use them for provider filtering (Story 14 Stage 3+)

### Phase 4: API and frontend

- `POST /api/trust/grant` — create/update trust grant
- `DELETE /api/trust/grant` — revoke trust grant
- `GET /api/trust/grants` — list outgoing grants
- `GET /api/trust/discoverable` — list peers/spaces discoverable to the current node
- Frontend: per-space trust configuration in space settings

## Acceptance Criteria

- [x] `TrustGrant` domain type with `can_discover`, `can_sync_from`, `can_announce_to` capabilities
- [x] Event-sourced trust state (grant/revoke/update events through `emit_strict`)
- [x] Directional discovery: Bob discoverable by Carol when Bob grants `can_discover`, regardless of Carol's grants to Bob
- [x] Per-space granularity: trust for Space X doesn't imply trust for Space Y
- [x] Announcement scoping: announcements only sent to peers with `can_announce_to` for that space (filter at `protocol/content_announce.rs::announce_content_to_peers`; pure-cache invariant covered by `multi_source_download::announce_excludes_peers_without_can_announce_to`, `announce_includes_only_peers_with_can_announce_to`, and `announce_ignores_inbound_grants`).
- [x] Global `trusted: bool` augmented with per-space grants (dual-track: both emitted on join/revoke)
- [x] ALPN trust negotiation protocol functional
- [x] API endpoints for trust management
- [x] No peer discoverable without explicit grant from that peer

## Scope Out

- Write capability delegation (`can_author`) — deferred to future story
- Cross-space trust inference (trust for X implies trust for Y) — explicitly not wanted
- Trust delegation (Bob grants Carol the ability to issue grants on his behalf) — future

## Dependencies

```mermaid
graph LR
    S14_1[Story 14 Stage 1: Space Concept] --> S18[Story 18: Directional Trust]
    S18 --> S14_3[Story 14 Stage 3: Provider Registry]
    S18 --> S14_5[Story 14 Stage 5: Announcements]
```

## Risk Assessment

| Risk                                              | Severity | Mitigation                                                                     |
| ------------------------------------------------- | -------- | ------------------------------------------------------------------------------ |
| Migration from global trust loses existing access | Medium   | Generate grants for all shared spaces during migration; no-data-loss guarantee |
| Trust negotiation ALPN adds connection overhead   | Low      | Cache trust state; negotiate lazily on first space interaction                 |
| Per-space × per-peer grant matrix scales poorly   | Low      | Sparse representation; most peers share few spaces                             |

## SPDD Gate

Full SPDD cycle required:

- `/spdd-reasons-canvas` before implementation
- Co-commit canvas + code
- `/spdd-code-review` after implementation

## Archive

- archived: 2026-10-28
