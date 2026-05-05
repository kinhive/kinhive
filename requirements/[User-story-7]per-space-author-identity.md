# User Story 7: Per-Space Author Identity to Prevent Cross-Space Correlation

## Status

- State: Phase 1 Implemented
- Readiness: Done (Phase 1 — backwards compat removed)
- Priority: Medium

## Summary

As a privacy-conscious user, I want each space I participate in to use a unique iroh-docs AuthorId so that peers with access to multiple spaces cannot correlate my activity across them.

## Problem Statement

iroh-docs assigns a single default AuthorId per node via `author_default()`. This AuthorId is used for all document writes across every space on the node. Because iroh-docs replicates all entries (including AuthorIds) to every peer with access, a peer who can read multiple spaces sees the same AuthorId appearing in each.

### Privacy Impact

If Alice shares Space X with Elaine, and Bob shares Space Y with Elaine, and Alice also contributed to Space Y — Elaine can observe the same AuthorId α in both Space X and Space Y, concluding that the same node (and likely the same person) wrote in both spaces. This leaks social graph information that neither Alice nor Bob intended to reveal.

### Current Implementation

```rust
// In share_service::create_share() and handlers
let author_id = state.docs.author_default().await.unwrap();
doc.set_bytes(author_id, "meta:name", ...).await.unwrap();
```

The same `author_id` is used for every document write on the node.

## Acceptance Criteria

### Phase 1: Per-Space Author Creation

- [ ] When creating a new space (`share_create`), generate a fresh AuthorId via `docs.author_create()` instead of using `author_default()`
- [ ] Persist the per-space AuthorId mapping in SQLite (new column in mirror_state or new table)
- [ ] When writing to a space, look up the space's AuthorId from the mapping
- [ ] Existing spaces continue using `author_default()` (migration is Phase 2)

### Phase 2: Author Migration for Existing Spaces

- [ ] On startup, check each space for a stored per-space author
- [ ] If missing, create one and start using it for new writes
- [ ] Old entries written with the default author remain readable (AuthorId is per-entry, not per-doc)

### Phase 3: Documentation

- [ ] Document the privacy model in `docs/03-connection-security.md`
- [ ] Add to the security model: "AuthorIds are not correlated across spaces"

## Technical Context

```mermaid
graph LR
    subgraph "Current: Single Author"
        N[Node] --> A["AuthorId α"]
        A --> S1["Space X: entry by α"]
        A --> S2["Space Y: entry by α"]
        S1 --> E["Elaine sees α in both"]
        S2 --> E
    end
```

```mermaid
graph LR
    subgraph "Target: Per-Space Authors"
        N[Node] --> A1["AuthorId α₁"]
        N --> A2["AuthorId α₂"]
        A1 --> S1["Space X: entry by α₁"]
        A2 --> S2["Space Y: entry by α₂"]
        S1 --> E["Elaine sees different IDs"]
        S2 --> E
    end
```

## Files Likely Affected

- `packages/backend/src/services/share_service.rs` — `create_share()`, any write functions
- `packages/backend/src/store/mirror_state.rs` — new author mapping persistence
- `packages/backend/src/handlers/shares.rs` — if any direct author usage remains
- `packages/backend/src/fs/watcher.rs` — watcher writes use author_default()
- `packages/backend/src/lib.rs` — app startup author restoration

## Out of Scope

- Shared space author (all writers use one key) — alternative design, not pursued
- AuthorId rotation within a space
- Cross-device author linking (separate concern)

## Dependencies

- Requires `docs.author_create()` API (available in iroh-docs 0.98.0)
- No external dependencies
