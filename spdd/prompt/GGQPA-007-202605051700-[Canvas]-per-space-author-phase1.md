# REASONS Canvas: Per-Space Author Identity — Phase 1

## Requirement

Implements [User Story 7](../archive/User-story-7/requirements/[User-story-7]per-space-author-identity.md) Phase 1: prevent cross-space AuthorId correlation by generating a fresh AuthorId for each new space.

## Environment

- **Runtime**: Rust async (tokio), single-process
- **Persistence**: rusqlite (mirror_state.sqlite3)
- **Key dependency**: iroh-docs `AuthorId`, `DocsApi::author_create()`

## Analysis

The privacy impact is documented in the [Evergreen Test Traceability analysis](../analysis/GGQPA-XXX-202605031700-[Analysis]-evergreen-test-traceability.md) AuthorId Cross-Space Correlation Addendum.

### Key Decision: Per-Space vs Shared Authors

Per-space authors (one unique AuthorId per space per node) were chosen over a single shared space author because:

- It prevents cross-space correlation without requiring trust between space owners
- The iroh-docs API natively supports `author_create()` with zero overhead
- Backward compatible: existing spaces fall back to `author_default()`

Rejected alternative: Shared space author (all writers use one key) — requires key distribution infrastructure not yet in place.

## Specification

### Author Creation (Phase 1)

When creating a new space via `create_share()`:

1. Call `docs.author_create()` to generate a fresh `AuthorId`
2. Persist `(share_id, author_id)` in `space_authors` table
3. Use the fresh author for `meta:name` and `meta:createdAt` writes

### Author Resolution

When writing to any space (watcher, scans):

1. Look up `space_authors` table by `share_id`
2. If found, parse and use the stored `AuthorId`
3. If not found (pre-migration space), fall back to `docs.author_default()`

### Schema Addition

```sql
CREATE TABLE IF NOT EXISTS space_authors (
    share_id   TEXT NOT NULL PRIMARY KEY,
    author_id  TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);
```

### Files Changed

- `store/mirror_state.rs`: Schema + `upsert_space_author()` / `get_space_author()`
- `services/share_service.rs`: `create_share()` uses `author_create()`, `resolve_space_author()` helper
- `fs/watcher.rs`: `resolve_author()` replaces 3× `author_default()` calls
- `specs/space-identity.md`: New § Per-Space Author Identity

## Norms

- Backend norms: `spdd/template/backend-norms.md`

## Safeguards

- Backward compatible: no behavior change for existing spaces
- Per-space author is created in the same transaction as space creation
- Resolution always falls back to `author_default()` if no mapping exists
- Unit test covers upsert, lookup, and replace semantics
