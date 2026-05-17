# User Story 54: Chunk-Level Parallel Downloads from Multiple Providers

## Status

- State: Draft
- Readiness: Analysis complete (GGQPA-009), needs iroh-blobs range API validation
- Priority: Low (optimization — only benefits files > 1 MB with multiple providers available)
- Depends on: Story 14 (multi-source download — Done), Story 18 (directional trust — Done)
- SPDD Classification: Full (new download architecture with behavioral changes)

## Story

As a user syncing large files across multiple trusted peers,
I want downloads to utilize all available providers in parallel at the chunk level,
so that large file transfers complete faster than any single provider could deliver.

## Problem

The current multi-source download system (Story 14 Stage 6) races **whole-blob downloads** across multiple providers. The first provider to deliver the entire blob wins; all others are cancelled. This has three significant limitations:

1. **Throughput capped at single-provider speed**: A 500 MB file downloads at the speed of one provider, even when 5 other providers could each contribute bandwidth in parallel.

2. **Wasted work on cancellation**: If Provider A delivers 90% and Provider B delivers 100%, Provider A's 450 MB of transferred data is completely discarded.

3. **No mid-transfer recovery**: If a provider fails at 80% completion, the entire download restarts from scratch with the next provider. For a 1 GB file at 5 MB/s, that's 160 seconds of work thrown away.

### Scale of Impact

| Scenario                           | Current behavior                | With chunk parallelism        |
| ---------------------------------- | ------------------------------- | ----------------------------- |
| 100 MB file, 3 providers at 5 MB/s | 20s (one provider wins)         | ~7s (all contribute)          |
| 1 GB file, 5 providers at 5 MB/s   | 200s (one provider wins)        | ~45s (all contribute)         |
| 1 GB file, provider fails at 80%   | 360s (200s wasted + 200s retry) | 210s (reassign 20%, continue) |

## Business Value

1. **Faster large-file sync**: Development artifacts, media files, and archives commonly exceed 100 MB. Users sharing development directories will see dramatic speed improvements.
2. **Bandwidth efficiency**: All available provider bandwidth is utilized, not just the fastest single pipe.
3. **Resilience to provider failures**: Mid-transfer failures only lose the in-flight range, not the entire download. Recovery is proportional to the remaining work.
4. **Foundation for offline-first**: With resume support, large downloads survive application restarts and network interruptions gracefully.

## Architecture Context

### How BitTorrent Does It

BitTorrent pioneered chunk-level parallelism in peer-to-peer file distribution. Key mechanisms:

1. **Piece splitting**: Files are divided into pieces (256 KB - 4 MB), each with an independent integrity hash. Pieces are further split into blocks (16 KB) for wire-protocol requests.

2. **Rarest-first selection**: Download pieces that the fewest peers have first, maximizing swarm-wide availability. This is less critical in our trust-based system but could optimize content propagation.

3. **Multi-peer piece assembly**: Different blocks of the same piece come from different peers. A piece is verified (hash checked) only when all its blocks arrive.

4. **Pipelining**: Multiple outstanding requests per peer keep connections fully saturated. In BitTorrent this is 5-16 pending requests per TCP connection.

5. **Endgame mode**: When a download is nearly complete (last few pieces), all remaining blocks are requested from ALL peers simultaneously. First response wins; cancel messages are sent to others. This prevents the "slow last piece" problem.

6. **Tit-for-tat incentives**: Peers preferentially serve peers that upload the most back. Encourages contribution. (Less relevant in our trust-based system.)

### How iroh-blobs Enables This

iroh-blobs uses BLAKE3 verified streaming with a tree structure:

- **1024-byte chunks** form the leaf level
- **BLAKE3 tree nodes** provide integrity verification at any granularity
- **`ChunkRanges`** type represents arbitrary sets of chunk indices
- **`GetRequest`** accepts `ChunkRanges` to fetch only specific parts of a blob
- **FsStore** persists received ranges to disk incrementally (no full-blob-in-memory required)
- **`BlobStatus`** reports which ranges are locally available

This maps directly to BitTorrent's piece model: we can request any range from any provider, verify it independently against the BLAKE3 tree, and store it incrementally.

### Key Insight

iroh-blobs already supports partial blob storage and range requests. The missing piece is a **coordinator** that:

1. Divides a blob into ranges
2. Assigns ranges to providers
3. Tracks progress per provider
4. Handles failures by reassigning ranges
5. Determines when the blob is complete

## Design

### Strategy Selection

Not all files benefit from chunk-level parallelism. The system should automatically choose the optimal strategy based on file size and available providers:

```
┌─────────────────────────────────────────────────────────────┐
│                    Strategy Selection                         │
├─────────────────────────────────────────────────────────────┤
│ File < 1 MB OR 1 provider  →  Whole-blob racing (current)   │
│ File 1-64 MB, 2+ providers →  Static striped download       │
│ File > 64 MB, 2+ providers →  Adaptive bandwidth-weighted   │
│ File > X, < 10% remaining  →  Endgame mode (all providers)  │
└─────────────────────────────────────────────────────────────┘
```

### Static Striped Download

For medium files (1-64 MB), divide into fixed-size stripes and assign round-robin:

- **Stripe size**: 1 MB (configurable via `CHUNK_DOWNLOAD_STRIPE_SIZE` env var)
- **Assignment**: Provider 0 gets stripes 0, 3, 6...; Provider 1 gets 1, 4, 7...; etc.
- **Failure handling**: If a provider fails, their pending stripes go back to the unassigned pool and are picked up by the next available provider.
- **Completion**: When all stripes are received and verified, read the full blob from local store.

### Adaptive Bandwidth-Weighted Download

For large files (> configurable threshold, default 64 MB via `CHUNK_DOWNLOAD_LARGE_FILE_SIZE` env var), assign ranges proportional to measured provider bandwidth:

- **Speed measurement**: Use `DownloadStatsTracker` (Story 14) for historical speed data
- **Initial assignment**: Equal split for new providers; proportional split for known providers
- **Dynamic rebalancing**: Every N seconds, check progress. If a provider is significantly slower than expected, shrink their remaining assignment and give the excess to faster providers.
- **Minimum range size**: 64 KB (prevents overhead from dominating small ranges)

### ChunkedDownloadCoordinator

The core state machine:

```
States per provider:
  - Idle: Not currently downloading
  - Active(range): Downloading a specific range
  - Failed: Connection lost or error

Coordinator state:
  - received_ranges: Set of chunks we have locally
  - pending: Map<ProviderId, assigned_range>
  - unassigned: Set of chunks nobody is working on
  - complete: All chunks received

Transitions:
  START → Assign initial ranges to all providers → Active
  Active + RangeComplete → Check completion → Assign next range OR Complete
  Active + ProviderFailed → Move range to unassigned → Reassign to another
  Active + SlowProvider → Split range → Reassign excess to faster provider
  remaining_bytes < endgame_threshold → Endgame mode (Story 57)
```

### Endgame Mode (Deferred to Story 57)

Endgame mode is extracted to a separate user story (Story 57) to keep this story focused on the core striped/adaptive download. See Story 57 for details.

Brief summary: when remaining bytes drop below a configurable threshold (default 10 MB via `CHUNK_DOWNLOAD_ENDGAME_THRESHOLD_MB`), request all remaining ranges from ALL active providers. First response per chunk wins.

### Wire Protocol Considerations

iroh-blobs `GetRequest` already supports range requests:

```rust
let request = GetRequest {
    hash: HashAndFormat::raw(blob_hash),
    ranges: ChunkRanges::from(start_chunk..end_chunk),
};
```

No new ALPN or protocol extension needed. The existing blobs ALPN handles range requests natively.

### Resume Support

On application restart or network reconnection:

1. Check `store.status(hash)` to determine locally available ranges
2. Compute `needed = all_ranges - local_ranges`
3. Enter the download coordinator with `needed` as the starting unassigned set
4. Download only what's missing

This makes large downloads resilient to crashes, network changes, and application restarts.

## Acceptance Criteria

### Phase 1: Range-Aware Download (Foundation)

- [ ] `download_range_from_provider()` accepts `ChunkRanges` and fetches only those ranges
- [ ] `get_local_ranges(hash)` returns which ranges of a blob are locally available
- [ ] For complete blobs, `get_bytes()` still works as before (no regression)
- [ ] Unit test: download specific range from provider, verify it's stored
- [ ] Unit test: check local ranges after partial download

### Phase 2: Static Striped Download

- [ ] `ChunkedDownloadCoordinator` implements the core state machine
- [ ] Round-robin stripe assignment across available providers
- [ ] Automatic strategy selection based on file size threshold
- [ ] Provider failure triggers range reassignment (no restart from scratch)
- [ ] Integration test: 3 providers, 10 MB file, all contribute stripes
- [ ] Integration test: 1 of 3 providers fails mid-download, recovers gracefully
- [ ] Configuration: `CHUNK_DOWNLOAD_STRIPE_SIZE` env var (default: 1 MB)
- [ ] Configuration: `CHUNK_DOWNLOAD_MIN_FILE_SIZE` threshold (default: 1 MB)
- [ ] Configuration: `CHUNK_DOWNLOAD_LARGE_FILE_SIZE` threshold (default: 64 MB)
- [ ] Files below threshold use existing whole-blob racing (no regression)

### Phase 3: Adaptive Bandwidth Weighting

- [ ] Per-provider bandwidth estimation from `DownloadStatsTracker` history
- [ ] Larger ranges assigned to faster providers (proportional to speed)
- [ ] Dynamic rebalancing: slow providers get smaller assignments mid-download
- [ ] Integration test: simulate fast/slow providers, verify fast gets more work
- [ ] Configuration: `CHUNK_DOWNLOAD_LARGE_FILE_SIZE` threshold (default: 64 MB)

### Phase 4: Resume and Partial Progress (was Phase 5)

- [ ] On startup, check partial blob availability via store status
- [ ] Only download missing ranges (no re-downloading existing chunks)
- [ ] Integration test: simulate crash at 50%, restart, verify only 50% downloaded
- [ ] Progress reporting includes "X% already available locally"

## Technical Notes

### Chunk Sizes and Overhead

| Range Size     | Overhead (BLAKE3 tree) | Effective payload | Connections needed (100 MB file) |
| -------------- | ---------------------- | ----------------- | -------------------------------- |
| 16 KB          | ~2% tree nodes         | 98%               | 6400 ranges                      |
| 64 KB          | ~0.5% tree nodes       | 99.5%             | 1600 ranges                      |
| 256 KB         | ~0.1% tree nodes       | 99.9%             | 400 ranges                       |
| 1 MB (default) | negligible             | ~100%             | 100 ranges                       |

1 MB stripe size is the default: negligible overhead, sufficient parallelism granularity for typical file sizes, configurable for fine-tuning.

### Memory Model

The coordinator state is lightweight (~100 bytes per active range). The actual blob data is stored directly in FsStore — never held in application memory. For a 1 GB file with 256 KB stripes:

- 1024 ranges × ~100 bytes tracking = ~100 KB coordinator memory (1 MB stripes)
- Blob data stored to disk by iroh-blobs FsStore (zero application memory)

### Concurrency Model

```
Coordinator task (1):
  - Maintains state machine
  - Assigns/reassigns ranges
  - Monitors progress

Provider tasks (N, bounded by max_concurrent_downloads):
  - Each downloads its assigned range
  - Reports completion/failure to coordinator
  - Uses existing iroh QUIC connections
```

The coordinator communicates with provider tasks via mpsc channels. This is the same pattern as the current JoinSet approach but with explicit range tracking.

### Interaction with Existing Systems

| System                    | Impact                                                                                         |
| ------------------------- | ---------------------------------------------------------------------------------------------- |
| `ContentProviderRegistry` | No change — still provides the list of available providers                                     |
| `DownloadStatsTracker`    | Extended with per-provider bandwidth estimates                                                 |
| `content_announce.rs`     | No change — announces complete blob availability after all ranges received                     |
| `trust_announce.rs`       | No change — trust filtering still happens at the top level                                     |
| `share_service.rs`        | Transparent — `get_bytes_multi_source()` returns `(Bytes, bool)`; caller batches announcements |
| `BlobShareIndex`          | No change — registered after complete blob download                                            |

### Backwards Compatibility

The strategy selector ensures:

- Small files (< 1 MB): Use existing whole-blob racing. No behavior change.
- Single provider available: Skip coordinator. Direct download as before.
- Chunk parallelism is purely an optimization; the API contract is unchanged.

## Dependencies

```mermaid
graph LR
    S14[Story 14: Multi-Source<br>Done] --> S54P1[Phase 1: Range Downloads]
    S54P1 --> S54P2[Phase 2: Static Striping]
    S54P2 --> S54P3[Phase 3: Adaptive BW]
    S54P3 --> S54P4[Phase 4: Resume]
    S54P2 -.-> S57[Story 57: Endgame Mode]
```

- **Story 14 (Done)**: Provides `multi_source_download.rs`, `DownloadStatsTracker`, `ContentProviderRegistry`, trust filtering
- **iroh-blobs `GetRequest` range support**: Must verify range requests work with current FsStore (Phase 1 validation)
- **Story 46 (Tier 3 deferred)**: If blob store uses SQLite (future), range storage semantics may differ

## Risk Assessment

| Risk                                              | Severity | Mitigation                                                                       |
| ------------------------------------------------- | -------- | -------------------------------------------------------------------------------- |
| iroh-blobs range requests don't work as expected  | High     | Phase 1 validates this before building coordinator; bail to whole-blob if broken |
| Coordinator complexity introduces bugs            | Medium   | Extensive state-machine testing; fallback to whole-blob on coordinator error     |
| Overhead exceeds benefit for small files          | Low      | Strategy selector bypasses coordinator for files < threshold                     |
| QUIC connection overhead per range request        | Low      | Reuse connections across ranges (iroh handles this)                              |
| Provider sends corrupt data for a range           | Low      | BLAKE3 tree verification catches it; blacklist provider for that range           |
| Range reassignment thrashing                      | Medium   | Minimum assignment duration before reassignment; exponential backoff on reassign |
| FsStore partial blob eventually garbage-collected | Medium   | Use temp_tag to prevent GC until download completes; verify with store.has()     |

## Effort Estimate

- **Phase 1**: Small (1-2 hours) — validate iroh-blobs range API, add helper functions
- **Phase 2**: Large (2-3 days) — coordinator state machine, integration tests, strategy selection
- **Phase 3**: Medium (1 day) — bandwidth estimation, dynamic rebalancing
- **Phase 4**: Medium (1 day) — resume logic, partial progress detection

**Total**: ~4-6 engineering days (endgame mode deferred to Story 57)

## Scope Out

- **Piece selection optimization (rarest first)**: Our system doesn't have the swarm dynamics that make this critical. Content is immutable and the owner always has everything. Could be added later if content propagation speed across many peers becomes important.
- **Tit-for-tat incentives**: Our trust model handles access control. No need for bandwidth-based reciprocity.
- **Upload while downloading**: BitTorrent peers serve pieces they've received to others while still downloading. We already handle this via content announcement (Stage 5) after blob completion. Announcing partial availability during download could be a future optimization.
- **DHT-based provider discovery**: Our system is invitation-only. Provider discovery uses ContentProviderRegistry populated from trust grants.
- **Encrypted chunk storage**: Separate concern (backup-space feature).
- **Cross-blob deduplication**: If multiple blobs share chunks (HashSeq in iroh-blobs), could avoid re-downloading. Future optimization.

## SPDD Gate

Each phase requires full SPDD cycle:

- `/spdd-reasons-canvas` before implementation
- Co-commit canvas + code
- `/spdd-code-review` after implementation

## References

- BEP 3: [The BitTorrent Protocol Specification](https://www.bittorrent.org/beps/bep_0003.html)
- iroh-blobs `GetRequest` and `ChunkRanges`: `iroh_blobs::protocol::GetRequest`
- BLAKE3 verified streaming: [blake3 spec](https://github.com/BLAKE3-team/BLAKE3-specs)
- Analysis: `spdd/analysis/GGQPA-009-202605162300-[Analysis]-chunk-level-parallel-downloads.md`
- Story 14 implementation: `packages/backend/src/sync/multi_source_download.rs`
