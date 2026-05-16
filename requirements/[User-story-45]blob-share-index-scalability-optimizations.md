# User Story 45: BlobShareIndex Scalability Optimizations

## Status

- State: Draft
- Readiness: Analysis complete (see `spdd/analysis/GGQPA-006-202605161900-[Analysis]-blob-share-index-scalability.md`), implementation not yet prioritized
- Priority: Low (current usage well within bounds; monitor via memory budget tests)
- Related: Story 6 (blob auth), Story 1 (memory budgets)

## Story

As a user with large or numerous shares,
I want the blob authorization index to remain memory-efficient as my content grows,
so that the backend does not consume excessive RAM or degrade in performance.

## Problem

The `BlobShareIndex` in `blob_auth.rs` uses an in-memory `HashMap<Hash, HashSet<String>>` that grows unboundedly with the number of tracked blob hashes. At ~228 bytes per entry, this is acceptable for small deployments (<50K files, <15 MB) but could reach 500+ MB for power users with 2M+ files across 20+ shares.

Additional concerns:

- No eviction: deleted files leave stale hashes in the index until restart
- RwLock contention: large batch registrations block all concurrent reads
- Cold start: index is empty until sync completes for all shares (fail-open during this window)

## Acceptance Criteria

### Tier 1: Deregistration (implement with Story 6 Phase 3 completion)

- [x] `deregister_share(share_id)` removes all entries for a share when it is removed
- [ ] Stale hash eviction: when sync discovers a hash is no longer in a share, remove it from the index
- [ ] Unit tests for deregistration

### Tier 2: Compact Representation (implement when scale pressure observed)

- [ ] Use `NamespaceId` (32 bytes) instead of `String` (52 bytes) as share identifier
- [ ] Use `SmallVec<[NamespaceId; 1]>` instead of `HashSet` for the common single-share case
- [ ] Sharded RwLock (N=16 shards by first hash byte) to reduce write contention
- [ ] Memory budget test covers BlobShareIndex contribution to RSS

### Tier 3: Bounded Memory (implement if RSS exceeds budget)

- [ ] Bloom filter pre-check before HashMap lookup
- [ ] Disk-backed index (SQLite or mmap) for cold entries
- [ ] LRU eviction for entries not accessed within N minutes

## Technical Notes

- Current per-entry cost: ~228 bytes (32-byte hash + HashMap overhead + HashSet + String)
- Break-even for Tier 2: ~50K entries (saves ~1 MB for compact IDs, more for SmallVec)
- Sharding reduces p99 latency under concurrent access but adds complexity
- Bloom filter: false positive rate of 1% at 10 bits/element → 2.5 MB for 2M entries

## Dependencies

- Story 6 Phase 3 (blob auth) — completed
- Story 1 (memory budgets) — provides regression guard

## Effort Estimate

- Tier 1: Small (1-2 hours)
- Tier 2: Medium (half day)
- Tier 3: Large (1-2 days)
