# User Story 46: BlobShareIndex Bounded Memory (SQLite-Backed)

## Status

- State: Draft
- Readiness: Deferred — implement when RSS exceeds memory budget or shares routinely exceed 100K files
- Priority: Low (deferred)
- Related: Story 45 (Tier 1+2, in-memory optimizations), Story 6 (blob auth), Story 1 (memory budgets)

## Story

As a user sharing very large directories (e.g., node_modules with 100K+ files across multiple shares),
I want the blob authorization index to cap its RAM usage at a configurable bound,
so that the backend remains stable even under extreme content volumes.

## Problem

After Story 45 Tier 2 optimizations, the in-memory `BlobShareIndex` costs ~100 bytes per unique hash. At 2M files across 20 shares, this reaches ~200 MB — acceptable but not ideal. Users sharing multiple large development directories could push further.

The fundamental issue is that the HashMap is unbounded. No matter how compact each entry, at sufficient scale it will consume excessive RAM.

## Design: SQLite-Backed Index with In-Memory Cache

Trade RAM for SQLite I/O: keep a bounded in-memory cache (LRU or frequency-based) and spill cold entries to SQLite.

### Architecture

```mermaid
graph TB
    Lookup["shares_for_hash(hash)"] --> Cache["In-memory LRU cache<br/>(bounded, e.g. 50K entries)"]
    Cache -->|hit| Result["HashSet<ShareId>"]
    Cache -->|miss| SQLite["blob_share_index table"]
    SQLite --> Result
    Register["replace_share(share_id, hashes)"] --> SQLite
    Register --> CacheInvalidate["Invalidate affected cache entries"]
```

### SQLite Schema

```sql
CREATE TABLE IF NOT EXISTS blob_share_index (
    hash BLOB NOT NULL,           -- 32-byte iroh_blobs::Hash
    share_id BLOB NOT NULL,       -- 32-byte compact share ID
    PRIMARY KEY (hash, share_id)
);
CREATE INDEX idx_blob_share_by_share ON blob_share_index(share_id);
```

### Cache Strategy

- **LRU cache** with configurable max entries (default: 50K = ~5 MB)
- On cache miss: query SQLite, populate cache entry
- On `replace_share()`: write to SQLite, invalidate all cache entries for affected hashes
- On `deregister_share()`: DELETE from SQLite, invalidate cache

### Optional: Bloom Filter Pre-Check

- In-memory Bloom filter (1% FPR, 10 bits/element) for quick "definitely not tracked" rejections
- For 2M entries: ~2.5 MB Bloom filter avoids SQLite lookups for unknown hashes
- Rebuilt on startup from SQLite table

## Acceptance Criteria

- [ ] SQLite `blob_share_index` table persists hash→share mappings
- [ ] In-memory LRU cache with configurable max size (default 50K entries)
- [ ] Cache miss transparently falls through to SQLite
- [ ] `replace_share()` atomically updates SQLite + invalidates cache
- [ ] `deregister_share()` cleans SQLite + invalidates cache
- [ ] RAM usage for BlobShareIndex is bounded regardless of total hash count
- [ ] Cold-start: index is immediately available from SQLite (no waiting for sync)
- [ ] Benchmark: SQLite lookup adds <1ms p99 latency compared to in-memory
- [ ] Memory budget test verifies BlobShareIndex stays within bound
- [ ] Optional Bloom filter can be enabled via config flag

## Technical Notes

- SQLite writes are batched in transactions for `replace_share()` (INSERT OR REPLACE in chunks)
- Bloom filter is rebuilt on startup from SQLite scan (~2M entries in <1s)
- LRU eviction is per-hash, not per-share (a hash may appear in multiple shares)
- The LRU cache stores the full `SmallVec<ShareId>` per hash — same type as Tier 2

## Risk Assessment

| Risk                                        | Severity | Mitigation                                                      |
| ------------------------------------------- | -------- | --------------------------------------------------------------- |
| SQLite I/O adds latency to blob auth checks | Medium   | LRU cache absorbs hot path; Bloom filter rejects unknowns       |
| Transaction size for large replace_share()  | Low      | Batch inserts in chunks of 1000; use WAL mode                   |
| Cache invalidation complexity               | Low      | Conservative approach: invalidate entire cache on replace_share |

## Dependencies

- Story 45 Tier 1+2 (compact representation) — provides the types and API surface
- Story 1 (memory budgets) — regression guard

## Scope Out

- Distributed blob index across peers (future protocol concern)
- Compression of hash values (32 bytes is already compact)
- Partial index loading (all shares indexed on startup)
