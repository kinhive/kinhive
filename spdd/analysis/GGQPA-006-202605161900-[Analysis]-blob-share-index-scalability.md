# Analysis: BlobShareIndex Scalability and Memory Pressure

## Status

- **Date**: 2026-05-16
- **Context**: Story 6 Phase 3 introduced `BlobShareIndex` — an in-memory `HashMap<Hash, HashSet<String>>` mapping blob hashes to share IDs. This analysis evaluates memory consumption, indexing time, and proposes mitigations.

## Current Design

```rust
pub struct BlobShareIndex {
    inner: Arc<RwLock<HashMap<Hash, HashSet<String>>>>,
}
```

- **Key**: `iroh_blobs::Hash` — a Blake3 hash (32 bytes, stack-allocated)
- **Value**: `HashSet<String>` — set of share IDs (each a 52-char base32 `NamespaceId` string)
- **Population**: Called during sync when doc entries are discovered via `register_batch()`
- **Lookup**: Per-blob-request during `check_blob_access()` (hot path on every GET)

## Memory Model

### Per-Entry Cost (64-bit platform)

| Component                          | Size                                                            |
| ---------------------------------- | --------------------------------------------------------------- |
| HashMap bucket overhead            | ~64 bytes (key + value + metadata)                              |
| Hash key                           | 32 bytes (inline in bucket)                                     |
| HashSet<String> (1 share)          | 56 bytes (HashSet struct) + 1 heap String (~52 + 24 = 76 bytes) |
| **Total per unique hash, 1 share** | **~228 bytes**                                                  |
| Each additional share per hash     | +76 bytes (String in HashSet)                                   |

### Scaling Scenarios

| Scenario                               | Hashes    | Shares/hash | Estimated RAM |
| -------------------------------------- | --------- | ----------- | ------------- |
| Small (1 share, 1K files)              | 1,000     | 1           | ~228 KB       |
| Medium (5 shares, 10K files each)      | 50,000    | 1.2 avg     | ~12 MB        |
| Large (20 shares, 100K files each)     | 2,000,000 | 1.5 avg     | ~570 MB       |
| Dedup-heavy (shared media, 50K unique) | 50,000    | 5 avg       | ~17 MB        |

### Key Observations

1. **For typical personal use (1–5 shares, <50K files total)**: Memory is negligible (<15 MB).
2. **For power users (20+ shares, 100K+ files each)**: Memory could reach 500+ MB — problematic on constrained devices.
3. **Hash-to-share ratio matters**: Deduplicated content (same file in multiple shares) increases per-hash cost linearly with share count, but this is bounded by share count.
4. **Indexing time**: `register_batch()` acquires a write lock and iterates hashes. For 100K hashes, this is <10ms. But it blocks all concurrent reads during the write.

## Risk Assessment

### Low Risk (current usage)

- Personal backup tool with 1–5 shares and <50K files total
- Memory: <15 MB (well within Story 1's 64 MB RSS budget for the index alone)
- Indexing: sub-millisecond per sync batch

### Medium Risk (growth trajectory)

- As shares grow to 100K+ files, the index becomes a significant memory consumer
- The RwLock blocks all reads during batch registration
- No eviction: if a file is deleted from a share, its hash remains in the index forever (until restart)

### High Risk (theoretical scale)

- Million-file shares would consume ~500 MB just for the index
- No persistence: cold start requires re-indexing all shares from scratch (sync must complete before auth is effective)

## Proposed Mitigations

### Tier 1: Low-Effort (implement now)

1. **Deregister on share removal** — When `remove_share()` is called, purge all entries for that share_id from the index. _(Addresses refactor suggestion #2)_
2. **Deregister stale hashes** — When sync discovers a hash is no longer referenced by a share, remove it from the index.

### Tier 2: Medium-Effort (implement when scaling pressure observed)

3. **Use compact share IDs** — Store `NamespaceId` (32 bytes) instead of its string representation (52 bytes). Saves ~20 bytes per entry.
4. **Use `SmallVec<[NamespaceId; 1]>` instead of HashSet** — Most hashes belong to exactly 1 share. Avoids heap allocation in the common case.
5. **Sharded RwLock** — Split the HashMap into N shards (keyed by first byte of hash) to reduce write contention.

### Tier 3: High-Effort (implement if memory budget exceeded)

6. **Bloom filter pre-check** — Before index lookup, check a space-efficient Bloom filter. If negative, skip the full HashMap lookup entirely. Reduces read contention.
7. **Disk-backed index** — Move to SQLite or a memory-mapped structure. Trade latency for bounded RAM.
8. **LRU eviction** — Keep only recently-accessed hashes in memory; evict cold entries and re-check from source on miss.

## Indexing Time Analysis

| File count | `register_batch()` duration (estimated) |
| ---------- | --------------------------------------- |
| 1,000      | <1 ms                                   |
| 10,000     | ~2 ms                                   |
| 100,000    | ~15 ms                                  |
| 1,000,000  | ~150 ms                                 |

The write lock duration scales linearly. For the hot path (read), `shares_for_hash()` is O(1) HashMap lookup — fast regardless of index size.

**Cold start gap**: Until sync completes for all shares, the index is incomplete. During this window, unknown hashes fail open (by design), so new peer connections are allowed. This is acceptable for the current threat model (whitelist already gates connection-level access).

## Conclusion

For the current use case (personal backup tool, <50K files), BlobShareIndex is well within acceptable memory and performance bounds. The primary near-term actions are:

1. Add `deregister_share()` method (cleanup on removal) — **implement now**
2. Add hash eviction on sync entry deletion — **implement now**
3. Monitor RSS impact via Story 1 memory budget tests — **already in place**
4. Tier 2/3 mitigations should be considered if shares exceed 100K files or RSS exceeds 64 MB.

## Decision

- **Current design is acceptable** for the MVP/personal use target
- **Tier 1 mitigations** should be implemented immediately (they're cheap and prevent unbounded growth)
- **A user story** should track Tier 2 optimizations for when scale pressure is observed
