# REASONS Canvas — Story 18 Phase 2: Global Trust → Per-Space Trust Migration

| Field      | Value                                                                                                 |
| ---------- | ----------------------------------------------------------------------------------------------------- |
| Canvas ID  | GGQPA-018-202605112000-[Canvas]-directional-trust-phase2                                              |
| Story      | `spdd/archive/User-story-18/requirements/[User-story-18]per-space-directional-trust-model.md` Phase 2 |
| Status     | In Progress                                                                                           |
| Norms      | `spdd/template/backend-norms.md`                                                                      |
| Safeguards | `spdd/template/global-safeguards.md`                                                                  |
| Analysis   | `spdd/analysis/GGQPA-XXX-202605091500-[Analysis]-bilateral-trust-and-sharing-primitives.md`           |
| Phase 1    | `spdd/prompt/GGQPA-018-202605091800-[Canvas]-directional-trust-phase1.md` (Implemented)               |

---

## R — Requirement

Phase 2 migrates the **active trust path** from the global `PeerAccessState.trusted: bool` to per-space `TrustGrant` events. After this phase:

1. When a peer joins a share, `SpaceTrustGranted` events are emitted for each provider+space pair.
2. When a peer is revoked, `SpaceTrustRevoked` events are emitted for all their trust grants.
3. The `/api/peers` endpoint returns per-space trust information.
4. The legacy `PeerEvent::TrustAdded`/`TrustRemoved` events continue to be emitted for backward compatibility but the `PeerAccessState.trusted` field is derived from "has any active trust grants in the trust_state_cache."

**Key semantics**: When Carol joins Alice's Space X via a ticket, Carol's node records that Alice (identified by her node_id from the ticket) has granted Carol trust for Space X. The `TrustGrant` represents: "provider_node_id grants our_node_id the ability to discover and sync Space X."

---

## E — Existing Context

- Phase 1 delivered: `TrustCaps`, `TrustGrant`, `TrustState`, `TrustEvent`, `TrustReducer`, projection cache with `trust_state_cache` table, `trust_caps_for_space()`, `is_discoverable_by()`.
- Stream key format: `trust:{granter_node_id}:{grantee_node_id}`.
- `import_and_start_sync()` currently emits `PeerEvent::TrustAdded` per ticket node.
- `record_peer_grants()` emits `PeerEvent::GrantCreated` per peer+share and knows the share_id.
- `revoke_peer()` emits `PeerEvent::TrustRemoved` when peer was trusted.
- `/api/peers` queries `list_projected_trusted_peers()` which filters by `PeerAccessState.trusted`.
- No handlers currently emit `SpaceTrustGranted`/`SpaceTrustRevoked` events.

---

## A — Approach

### 1. Emit `SpaceTrustGranted` on share join

In `record_peer_grants()` (join_pipeline.rs), after creating the `GrantCreated` event, also emit a `SpaceTrustGranted` event for the same peer+share:

```rust
trust_event(
    format!("{provider_node_id}:{our_node_id}"),
    TrustEvent::SpaceTrustGranted {
        granter_node_id: provider_node_id.clone(),
        grantee_node_id: our_node_id.clone(),
        space_id: share_id.clone(),
        capabilities: TrustCaps {
            can_discover: true,
            can_sync_from: true,
            can_announce_to: false,  // Future: Phase 3 announcements
        },
    },
)
```

**Why in `record_peer_grants`**: This is where the share_id is known and per-peer grants are created. The trust grant is conceptually tied to the share grant.

### 2. Emit `SpaceTrustRevoked` on peer revocation

In `revoke_peer()` (peer_service.rs), for each affected share, emit `SpaceTrustRevoked`:

```rust
for share_id in &affected_shares {
    events.push(trust_event(
        format!("{peer_id_str}:{our_node_id}"),
        TrustEvent::SpaceTrustRevoked {
            granter_node_id: peer_id_str.to_owned(),
            grantee_node_id: our_node_id.clone(),
            space_id: share_id.clone(),
        },
    ));
}
```

### 3. Add `list_trust_grants_for_grantee()` query

New method on `ProjectionCache` to list all trust grants where a specific node is the grantee. This scans `trust_state_cache` rows matching `trust:*:{grantee_node_id}` pattern.

### 4. Update `/api/peers` response

Augment `PeerSessionResponse` with per-space trust capabilities. The `trusted: bool` field becomes derived: `true` if any space-level grant exists for this peer.

### Backward Compatibility

- Keep emitting `PeerEvent::TrustAdded`/`TrustRemoved` events (peer stream).
- Keep `PeerAccessState.trusted` field for existing consumers.
- Both old and new events are emitted atomically in the same `emit_strict` call.
- This means the trust information is dual-tracked until Phase 4 deprecates the old model.

---

## S — Spec Pointers

- `specs/authorization.md` § "Directional Trust Model"
- `specs/authorization.md` § "Defence-in-Depth Layers"
- `spdd/archive/User-story-18/requirements/[User-story-18]per-space-directional-trust-model.md` Phase 2

---

## O — Out of Scope

- Removing `PeerAccessState.trusted` field (future deprecation)
- ALPN trust negotiation protocol (Phase 3)
- Frontend trust management UI (Phase 4)
- Announcement scoping (Phase 3)
- Replacing `list_projected_trusted_peers()` — kept for backward compat

---

## N — Non-Functional

- Zero behavioral regression: existing join/revoke flows continue to work identically
- Trust events are persisted alongside peer events in the same transaction
- No new external dependencies
- All existing tests continue to pass

---

## S — Summary of Changes

| File                            | Change                                                              |
| ------------------------------- | ------------------------------------------------------------------- |
| `src/handlers/join_pipeline.rs` | Emit `SpaceTrustGranted` in `record_peer_grants()`                  |
| `src/services/peer_service.rs`  | Emit `SpaceTrustRevoked` in `revoke_peer()` for each affected share |
| `src/store/projection_cache.rs` | Add `list_trust_grants_for_grantee()` query method                  |
| `src/handlers/peer_api.rs`      | Include per-space trust caps in peers list response                 |
| `tests/api.rs` or unit tests    | Integration tests for trust grant/revoke lifecycle                  |
