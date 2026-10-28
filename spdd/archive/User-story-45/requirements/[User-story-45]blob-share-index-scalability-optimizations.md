# User Story 45: BlobShareIndex Scalability Optimizations

## Status

- State: Done
- Readiness: Tier 1 and Tier 2 complete (stale eviction, compact representation, sharded locks, memory budget tests).
- Priority: Medium (shares with >100K files like node_modules are realistic)
- Related: Story 6 (blob auth), Story 1 (memory budgets), Story 46 (Tier 3, deferred)

## Story

As a user with large or numerous shares,
I want the blob authorization index to remain memory-efficient as my content grows,
so that the backend does not consume excessive RAM or degrade in performance.

## Problem

The `BlobShareIndex` in `blob_auth.rs` uses an in-memory `HashMap<Hash, HashSet<String>>` that grows unboundedly with the number of tracked blob hashes. At ~228 bytes per entry, this is acceptable for small deployments (<50K files, <15 MB) but could reach 500+ MB for power users with 2M+ files across 20+ shares.

Realistic scale: a single share containing `node_modules` can easily exceed 100K files. Users sharing development directories will hit this routinely.

Additional concerns:

- No eviction: deleted files leave stale hashes in the index until restart
- RwLock contention: large batch registrations block all concurrent reads
- Cold start: index is empty until sync completes for all shares (fail-open during this window)

## Acceptance Criteria

### Tier 1: Stale Hash Eviction

- [x] `deregister_share(share_id)` removes all entries for a share when it is removed
- [x] `replace_share(share_id, hashes)` atomically replaces all hashes for a share during sync (evicts stale hashes from deleted files)
- [x] Unit tests for stale hash eviction

### Tier 2: Compact Representation

- [x] Use a fixed 32-byte share identifier instead of `String` (52 bytes)
- [x] Use `SmallVec<[ShareId; 1]>` instead of `HashSet` for the common single-share case
- [x] Sharded RwLock (N=16 shards by first hash byte) to reduce write contention
- [x] Memory budget test covers BlobShareIndex contribution to RSS

## Technical Notes

- Current per-entry cost: ~228 bytes (32-byte hash + HashMap overhead + HashSet + String)
- After Tier 2: ~100 bytes per entry (32-byte hash + HashMap overhead + SmallVec + 32-byte ID)
- Break-even for Tier 2: ~50K entries (saves ~1 MB for compact IDs, more for SmallVec)
- Sharding reduces p99 latency under concurrent access but adds complexity
- `replace_share()` is O(N) where N = total entries, but runs once per sync cycle per share

## Dependencies

- Story 6 Phase 3 (blob auth) — completed
- Story 1 (memory budgets) — provides regression guard
- Story 46 (Tier 3: bounded memory) — follow-up for SQLite-backed index

## Effort Estimate

- Tier 1: Small (1-2 hours)
- Tier 2: Medium (half day)
- Tier 3: Large (1-2 days)

## Archive

- archived: 2026-10-28
