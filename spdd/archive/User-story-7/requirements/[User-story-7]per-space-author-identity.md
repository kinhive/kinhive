# User Story 7: Per-Space Author Identity to Prevent Cross-Space Correlation

## Status

- State: Done
- Readiness: Verified
- Spec: specs/space-identity.md
- Priority: Medium

## Summary

As a privacy-conscious user, I want each space I participate in to use a unique iroh-docs AuthorId so that peers with access to multiple spaces cannot correlate my activity across them.

## Problem Statement

iroh-docs assigns a single default AuthorId per node via `author_default()`. This AuthorId is used for all document writes across every space on the node. Because iroh-docs replicates all entries (including AuthorIds) to every peer with access, a peer who can read multiple spaces sees the same AuthorId appearing in each.

### Privacy Impact

If Alice shares Space X with Elaine, and Bob shares Space Y with Elaine, and Alice also contributed to Space Y — Elaine can observe the same AuthorId α in both Space X and Space Y, concluding that the same node (and likely the same person) wrote in both spaces. This leaks social graph information that neither Alice nor Bob intended to reveal.

### Previous Implementation

```rust
// In share_service::create_share() and handlers
let author_id = state.docs.author_default().await.unwrap();
doc.set_bytes(author_id, "meta:name", ...).await.unwrap();
```

The same `author_id` was used for every document write on the node.

### Current Implementation

Kinhive now creates a fresh iroh-docs `AuthorId` for every Space and persists the mapping in the local mirror-state SQLite database. Local metadata writes, write-capable joins, file watcher writes, and watcher deletes resolve the Space's stored author before writing to iroh-docs. Missing mappings are errors; there is no fallback to `author_default()` for Space writes.

## Acceptance Criteria

### Phase 1: Per-Space Author Creation

- [x] When creating a new space (`share_create`), generate a fresh AuthorId via `docs.author_create()` instead of using `author_default()`
- [x] Persist the per-space AuthorId mapping in SQLite (`space_authors` table in mirror-state)
- [x] When writing to a space, look up the space's AuthorId from the mapping
- [x] Existing spaces do not use a compatibility fallback; missing mappings fail closed so cross-space correlation cannot silently return

### Phase 2: Author Migration for Existing Spaces

- [x] No automatic fallback migration is retained; all writable spaces must have a stored per-space author before writes start
- [x] Old entries written with the default author remain readable because AuthorId is per-entry, not per-doc
- [x] Runtime write paths fail closed on missing mappings rather than generating an implicit replacement during a write

### Phase 3: Documentation

- [x] Document the privacy model in `spdd/analysis/03-connection-security-design.md`
- [x] Add to the security model: "AuthorIds are not correlated across spaces"

## Verification

- `packages/backend/tests/api.rs::share_create_persists_distinct_per_space_authors` verifies two Spaces created by the same node persist different authors and write `meta:name` with the mapped author.
- `packages/backend/src/store/mirror_state.rs::tests::space_author_upsert_and_lookup` verifies `space_authors` persistence and replacement semantics.
- `specs/space-identity.md` documents per-space author lookup, storage, and fail-closed behavior.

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
- `packages/backend/src/handlers/join_pipeline.rs` — write-capable joins create and persist per-space authors
- `packages/backend/src/fs/watcher.rs` — watcher writes and deletes resolve the stored per-space author
- `specs/space-identity.md` — living Space identity specification
- `spdd/analysis/03-connection-security-design.md` — privacy/security model

## Out of Scope

- Shared space author (all writers use one key) — alternative design, not pursued
- AuthorId rotation within a space
- Cross-device author linking (separate concern)

## Dependencies

- Requires `docs.author_create()` API (available in iroh-docs 0.98.0)
- No external dependencies

## Archive

- archived: 2026-10-28
- superseded-by: specs/space-identity.md
