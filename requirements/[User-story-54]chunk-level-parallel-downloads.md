# User Story 54: Chunk-Level Parallel Downloads from Multiple Providers

## Status

- State: Draft
- Readiness: Analysis complete (GGQPA-009); target mechanism re-anchored on `GetRequest::blob_ranges` after Story 112 C′ removed the whole-blob race (PR #131).
- Priority: Low (optimization — only benefits files > 1 MB with two or more trusted providers)
- Depends on: Story 14 (multi-source download — Done), Story 18 (directional trust — Done), Story 112 (C′ content delivery — Implemented, PR #131)
- Related: Story 57 (endgame mode — blocked on this story's range machinery), Story 70 (three-peer harness; AC 5's "both providers served data" half waits on this story)
- SPDD Classification: Full (new download architecture with behavioral changes)

## Story

As a user syncing large files across multiple trusted peers,
I want one transfer to draw on several providers at range granularity,
so that a large file completes faster than any single provider could deliver it.

## Problem

The share path fetches a missing blob from one provider at a time. `get_bytes_multi_source` answers from the local store when the blob is complete; otherwise it hands the hash to the node's iroh-blobs `Downloader`, which takes its candidates from `RegistryDiscovery` — the content-provider registry for the space, filtered by `can_sync_from` — and runs with `SplitStrategy::None`. One provider serves the whole request, a failed provider hands over to the next, and the handover starts at byte zero (`specs/sync-reconciliation.md` SYNC-003, SYNC-005).

That leaves three limitations:

1. **Throughput capped at single-provider speed**: a 500 MB file downloads at the speed of one provider, even when five others could each contribute bandwidth in parallel.

2. **A failure costs the whole transfer**: a provider that dies at 90% hands over to the next provider, which restarts the blob from byte zero — every byte already received is transferred again.

3. **No mid-transfer recovery**: no range progress is planned against, so a crash, a reconnection or a peer restart restarts the blob.

`SplitStrategy::Split` is not the lever. Measured on two trusted providers, it fetches the whole 4 MiB blob from one provider and reports no per-provider progress; `specs/sync-reconciliation.md` SYNC-005 records that measurement as the reason chunked serving is unmet. Explicit ranges are the mechanism.

### Scale of Impact

| Scenario                           | Today (one provider per fetch)        | With range parallelism          |
| ---------------------------------- | ------------------------------------- | ------------------------------- |
| 100 MB file, 3 providers at 5 MB/s | 20 s (one provider wins)              | ~7 s (all contribute)           |
| 1 GB file, 5 providers at 5 MB/s   | 200 s (one provider wins)             | ~45 s (all contribute)          |
| 1 GB file, provider fails at 80%   | 360 s (160 s lost, refetch from zero) | ~200 s (the received 80% stays) |

## Business Value

1. **Faster large-file sync**: development artifacts, media files and archives commonly exceed 100 MB. Users sharing development directories see proportional speed improvements.
2. **Bandwidth efficiency**: all available provider bandwidth is used, not just the fastest single pipe.
3. **Resilience to provider failures**: a mid-transfer failure costs the in-flight range, not the whole download; recovery is proportional to the remaining work.
4. **Foundation for resume**: with a range checkpoint, large downloads survive application restarts and network interruptions.

## Architecture Context

### How BitTorrent Does It

BitTorrent pioneered chunk-level parallelism in peer-to-peer file distribution. Key mechanisms:

1. **Piece splitting**: files are divided into pieces (256 KB - 4 MB), each with an independent integrity hash. Pieces are further split into blocks (16 KB) for wire-protocol requests.

2. **Rarest-first selection**: download pieces that the fewest peers have first, maximizing swarm-wide availability. Less critical in our trust-based system, where the owner always holds the content.

3. **Multi-peer piece assembly**: different blocks of the same piece come from different peers. A piece is verified (hash checked) only when all its blocks arrive.

4. **Pipelining**: multiple outstanding requests per peer keep connections saturated (5-16 pending requests per TCP connection in BitTorrent).

5. **Endgame mode**: when a download is nearly complete, all remaining blocks are requested from ALL peers at once. First response wins; cancel messages go to the others. This prevents the "slow last piece" problem.

6. **Tit-for-tat incentives**: peers preferentially serve peers that upload the most back (less relevant in our trust-based system).

### How iroh-blobs Enables This

iroh-blobs uses BLAKE3 verified streaming with a tree structure:

- **1024-byte chunks** form the leaf level of the BLAKE3 tree.
- **`ChunkRanges`** (from `bao_tree`, re-exported by iroh-blobs) selects chunk indices, not byte offsets: `ChunkRanges::from(ChunkNum(a)..ChunkNum(b))`, where `ChunkNum(n)` is byte offset `n × 1024`.
- **`GetRequest::blob_ranges(hash, ranges)`** builds a request for exactly those chunks (`iroh_blobs::protocol::GetRequest`).
- **`Remote::execute_get(conn, request)`** (or `execute_get_with_opts`) drives the request over a connection to one provider on the blobs ALPN and yields a `GetProgress` stream of `GetProgressItem`. The store-backed `Remote` (`Store::remote()`) writes the received ranges into the local store as they arrive.
- **`FsStore`** persists received ranges to disk incrementally — no full-blob-in-memory requirement.
- **`BlobStatus`** reports `NotFound`, `Partial { size }` or `Complete { size }`. The partial case carries a byte count only, never a range map.

This maps directly to BitTorrent's piece model: any range can be requested from any provider, verified independently against the BLAKE3 tree, and stored incrementally.

### Key Insight

iroh-blobs already supports partial blob storage and range requests. The missing piece is a **coordinator** that:

1. Divides a blob into ranges
2. Assigns ranges to trusted providers
3. Tracks progress per provider
4. Handles failures by reassigning ranges
5. Determines when the blob is complete

## Design

### Strategy Selection

Not all files benefit from range parallelism. The fetch picks the strategy from file size and the number of trusted providers:

```
┌──────────────────────────────────────────────────────────────────────┐
│                        Strategy Selection                            │
├──────────────────────────────────────────────────────────────────────┤
│ File < 1 MB OR < 2 trusted providers →  Downloader path (whole blob) │
│ File 1-64 MB, 2+ trusted providers   →  Static striped ranges        │
│ File > 64 MB, 2+ trusted providers   →  Adaptive weighted ranges     │
│ remaining bytes < endgame threshold  →  Endgame mode (Story 57)      │
└──────────────────────────────────────────────────────────────────────┘
```

The downloader path is the one that exists today: `get_bytes_multi_source` → iroh-blobs `Downloader` with `RegistryDiscovery`, `SplitStrategy::None`, per-provider connect timeout and failover. It stays the path for small blobs and for blobs with a single trusted provider, so `specs/sync-reconciliation.md` SYNC-002/SYNC-003 keep describing those transfers unchanged.

### Provider Set and Trust

The coordinator's provider list comes from `RegistryDiscovery::trusted_providers(hash)` — the same registry and the same `can_sync_from` check the downloader path uses (SYNC-003, FETCH-001). The coordinator never builds an independent list and never contacts a provider the discovery did not return. An empty trusted set fails the fetch with the existing `no trusted providers` error instead of falling back to any registered provider.

### Static Striped Download

For medium files (1-64 MB), divide into fixed-size stripes and assign them round-robin:

- **Stripe size**: 1 MiB (1024 chunks) by default, via `CHUNK_DOWNLOAD_STRIPE_SIZE`.
- **Assignment**: provider 0 gets stripes 0, 3, 6…; provider 1 gets 1, 4, 7…; and so on.
- **Failure handling**: a failed provider's pending stripes return to the unassigned pool and are picked up by the next free provider. No stripe is re-fetched unless it never completed.
- **Completion**: when every stripe is stored the blob is complete, and the next `get_bytes_multi_source` call answers from the local store.

### Adaptive Bandwidth-Weighted Download

For large files (> `CHUNK_DOWNLOAD_LARGE_FILE_SIZE`, default 64 MiB), assign ranges proportional to measured provider bandwidth:

- **Measurement**: `DownloadStatsTracker`'s per-provider byte counter over time; equal split until a provider has history (average latency alone is not bandwidth).
- **Reassignment cadence**: every `CHUNK_DOWNLOAD_REBALANCE_INTERVAL_SECS` (default 10 s); a provider running below expectation loses its unassigned remainder to faster ones.
- **Minimum range size**: 64 KB (64 chunks), so per-request overhead stays small.

### ChunkedDownloadCoordinator

The core state machine:

```
States per provider:
  - Idle: Not currently downloading
  - Active(ranges): Downloading a specific range set
  - Failed: Connection lost or error

Coordinator state:
  - received_ranges: Chunk ranges already stored locally
  - pending: Map<ProviderId, assigned ranges>
  - unassigned: Ranges nobody is working on
  - complete: All ranges received

Transitions:
  START → Assign initial ranges to all trusted providers → Active
  Active + RangeComplete → Credit bytes to the provider → Check completion →
                           Assign next range OR Complete
  Active + ProviderFailed → Move its ranges to unassigned → Reassign
  SlowProvider → Shrink its unassigned remainder → Reassign excess
  remaining_bytes < endgame_threshold → Endgame mode (Story 57)
```

Every range in `Active` is one `GetRequest::blob_ranges` call, so the unit of reassignment is a range, not a blob.

### Local-Store-Hit and Caller Contract

`get_bytes_multi_source(state, share_id, content_hash) -> Result<(Bytes, bool)>` stays the single entry point:

- a complete blob is a local hit and returns `(bytes, false)` without network access (FETCH-002), so the coordinator is never reached for it;
- bytes served from providers return `(bytes, true)`, and `share_service` batch-announces those hashes.

The coordinator must preserve both halves: it must not report `was_remote = true` for a blob the store already held, and it must not lose the announcement for bytes any provider served.

### Endgame Mode (Deferred to Story 57)

Endgame mode is a separate user story (Story 57) to keep this story focused on the core striped/adaptive download. Brief summary: when the remaining bytes drop below `CHUNK_DOWNLOAD_ENDGAME_THRESHOLD_MB` (default 10 MB), request all remaining ranges from ALL trusted providers; the first response per chunk wins.

### Range Request Shape

```rust
let request = GetRequest::blob_ranges(
    hash,
    ChunkRanges::from(ChunkNum(first_chunk)..ChunkNum(end_chunk)),
);
remote.execute_get(conn, request).await?;
```

`conn` is a connection to one trusted provider over `iroh_blobs::ALPN`; `ChunkNum` counts 1024-byte chunks. No new ALPN or protocol extension is needed — the existing blobs protocol carries range requests natively.

### Resume Support

`BlobStatus` reports `Partial { size }` with a byte count but no range map, so the coordinator keeps its own checkpoint of received ranges per blob hash and persists it. On restart:

1. A blob the store reports `Complete` never enters the coordinator.
2. Otherwise compute `needed = all_chunks - checkpointed_chunks`.
3. Enter the coordinator with `needed` as the starting unassigned set.

Partial blobs are pinned against GC (`temp_tag`) until the coordinator finishes.

## Acceptance Criteria

### Phase 1: Range-Aware Fetch (Foundation)

- [ ] `download_range_from_provider(provider, hash, ranges)` builds `GetRequest::blob_ranges(hash, ranges)` and drives it through `Remote::execute_get`; the received chunks land in the local store
- [ ] Ranges are addressed as 1024-byte chunk indices (`ChunkRanges::from(ChunkNum(a)..ChunkNum(b))`), never as byte offsets
- [ ] A range request goes only to a provider `RegistryDiscovery::trusted_providers` returned for the space; a provider without `can_sync_from` is never contacted by the range path (test asserts the untrusted endpoint sees no connection)
- [ ] `DownloadStatsTracker` carries a per-provider byte counter; a completed range credits its byte length to the serving provider
- [ ] Unit test: fetch one range from a provider and assert the local store serves exactly those bytes
- [ ] `get_local_ranges(hash)` reports the ranges held in the coordinator checkpoint for a hash; `BlobStatus::Complete` short-circuits to the local-store-hit path and `Partial { size }` is never read as a range map

### Phase 2: Static Striped Download

- [ ] `ChunkedDownloadCoordinator` implements the state machine over `blob_ranges`
- [ ] Round-robin stripe assignment across the trusted providers
- [ ] Automatic strategy selection: files below 1 MB or with fewer than two trusted providers use the existing `get_bytes_multi_source` downloader path, with no coordinator spawned
- [ ] Provider failure returns its pending ranges to the unassigned pool and another trusted provider fetches them (no restart from byte zero)
- [ ] Integration test: three providers, 10 MB blob, every provider serves at least one stripe (extends the Story 70 swarm harness)
- [ ] Integration test: one of three providers fails mid-transfer, the remaining providers complete the blob, and the mirror file is materialized complete
- [ ] `get_bytes_multi_source` keeps its `(Bytes, bool)` contract and `share_service` announces only blobs with remotely served ranges
- [ ] Configuration: `CHUNK_DOWNLOAD_STRIPE_SIZE` (default 1 MiB), `CHUNK_DOWNLOAD_MIN_FILE_SIZE` (default 1 MiB), `CHUNK_DOWNLOAD_LARGE_FILE_SIZE` (default 64 MiB); range workers are bounded by the existing `MAX_CONCURRENT_DOWNLOADS` (default 3)

### Phase 3: Adaptive Bandwidth Weighting

- [ ] Per-provider bandwidth estimate from the `DownloadStatsTracker` byte counter over time
- [ ] Larger ranges assigned to faster providers, proportional to the estimate
- [ ] Rebalancing moves a slow provider's unassigned remainder to faster ones mid-download
- [ ] Integration test: one fast and one slow provider, the fast one is credited more bytes
- [ ] Configuration: `CHUNK_DOWNLOAD_REBALANCE_INTERVAL_SECS` (default 10); the size threshold is the existing `CHUNK_DOWNLOAD_LARGE_FILE_SIZE` from Phase 2

### Phase 4: Resume and Partial Progress

- [ ] The coordinator persists received ranges per blob hash
- [ ] A restart requests only the missing ranges
- [ ] Integration test: abort at 50%, restart, and only the missing half is requested
- [ ] Progress reporting includes the locally available share
- [ ] Partial blobs are pinned against GC until the coordinator completes them

## Technical Notes

### Chunk Sizes and Overhead

| Range Size     | Overhead (BLAKE3 tree) | Effective payload | Connections needed (100 MB file) |
| -------------- | ---------------------- | ----------------- | -------------------------------- |
| 16 KB          | ~2% tree nodes         | 98%               | 6400 ranges                      |
| 64 KB          | ~0.5% tree nodes       | 99.5%             | 1600 ranges                      |
| 256 KB         | ~0.1% tree nodes       | 99.9%             | 400 ranges                       |
| 1 MB (default) | negligible             | ~100%             | 100 ranges                       |

1 MiB stripe size is the default: negligible overhead and enough granularity for typical files, configurable for tuning.

### Memory Model

The coordinator state is lightweight (~100 bytes per active range). Blob data goes straight into the store — never into application memory. For a 1 GB file with 1 MiB stripes:

- 1024 ranges × ~100 bytes tracking = ~100 KB coordinator memory.
- Blob data stored to disk by `FsStore`, zero application memory.

### Concurrency Model

```
Coordinator task (1):
  - Maintains state machine
  - Assigns/reassigns ranges
  - Monitors progress

Range workers (N, bounded by MAX_CONCURRENT_DOWNLOADS):
  - Each drives execute_get for its assigned range set
  - Reports completion/failure to the coordinator
  - Reuses iroh QUIC connections through the shared endpoint
```

The coordinator communicates with range workers over mpsc channels.

### Interaction with Existing Systems

| System                    | Impact                                                                                                 |
| ------------------------- | ------------------------------------------------------------------------------------------------------ |
| `ContentProviderRegistry` | No change — still the provider source for a blob                                                       |
| `RegistryDiscovery`       | Reused — the coordinator takes its provider list from `trusted_providers()`                            |
| `DownloadStatsTracker`    | Extended with a per-provider byte counter                                                              |
| `content_downloader`      | Unchanged — keeps serving blobs below the coordinator threshold                                        |
| `content_announce.rs`     | No change — complete blobs are announced after the fetch returns                                       |
| `share_service.rs`        | Unchanged — `get_bytes_multi_source()` still returns `(Bytes, bool)`; the caller batches announcements |
| `BlobShareIndex`          | No change — registered after the complete blob download                                                |
| `sync-reconciliation.md`  | SYNC-005 flips from "not met" to met when chunked serving lands                                        |

### Backwards Compatibility

- Small files (< 1 MB) and single-provider blobs: existing downloader path, no behavior change.
- The `get_bytes_multi_source` signature and its local-hit contract are unchanged.
- Range parallelism is purely an optimization: no API, ticket or authorization surface changes.

## Dependencies

```mermaid
graph LR
    S14[Story 14: Multi-Source<br>Done] --> S112[Story 112 C′<br>registry-backed fetch]
    S112 --> S54P1[Phase 1: Range Fetch]
    S54P1 --> S54P2[Phase 2: Static Striping]
    S54P2 --> S54P3[Phase 3: Adaptive BW]
    S54P3 --> S54P4[Phase 4: Resume]
    S54P2 -.-> S57[Story 57: Endgame Mode]
```

- **Story 14 (Done)**: provides `multi_source_download.rs`, `DownloadStatsTracker`, `ContentProviderRegistry`, trust filtering.
- **Story 112 C′ (Implemented, PR #131)**: `get_bytes_multi_source` drives the iroh-blobs `Downloader` through `RegistryDiscovery`; this story adds the range path on top of that contract.
- **iroh-blobs 0.103.1**: `GetRequest::blob_ranges` (`protocol.rs`) and `Remote::execute_get` (`api/remote.rs`) exist; Phase 1 proves them end-to-end against `FsStore`.
- **Story 46 (Tier 3 deferred)**: if the blob store moves to SQLite (future), range storage semantics may differ.

## Risk Assessment

| Risk                                                    | Severity | Mitigation                                                                                                                 |
| ------------------------------------------------------- | -------- | -------------------------------------------------------------------------------------------------------------------------- |
| Range requests do not persist partial blobs as expected | High     | Phase 1 proves the store round-trip for one range before the coordinator is built                                          |
| Coordinator bypasses the trust filter                   | High     | Provider list is `RegistryDiscovery::trusted_providers()`; a Phase 1 test asserts an untrusted endpoint is never contacted |
| Coordinator complexity introduces bugs                  | Medium   | State-machine unit tests; fall back to the downloader path on coordinator error                                            |
| Overhead exceeds benefit for small files                | Low      | Strategy selector keeps the downloader path below the threshold                                                            |
| QUIC connection overhead per range request              | Low      | Reuse pooled connections across ranges (iroh handles this)                                                                 |
| Provider serves corrupt data for a range                | Low      | BLAKE3 tree verification rejects it; blacklist the provider for that range                                                 |
| Range reassignment thrashing                            | Medium   | Minimum assignment duration before reassignment; exponential backoff                                                       |
| Partial blob garbage-collected mid-download             | Medium   | `temp_tag` pin until the coordinator completes; verify with `store.has()`                                                  |
| Resume trusts a stale range map                         | Medium   | Checkpoint keyed by blob hash; a `Complete` status always wins over the checkpoint                                         |

## Effort Estimate

- **Phase 1**: Small (1-2 hours) — range helper over `blob_ranges` + `execute_get`, byte counter, store round-trip test
- **Phase 2**: Large (2-3 days) — coordinator state machine, integration tests, strategy selection
- **Phase 3**: Medium (1 day) — bandwidth estimation, rebalancing
- **Phase 4**: Medium (1 day) — range checkpoint, resume path

**Total**: ~4-6 engineering days (endgame mode deferred to Story 57).

## Scope Out

- **Piece selection optimization (rarest first)**: our system has no swarm dynamics that make this critical; content is immutable and the owner always holds everything. Revisit if content propagation across many peers becomes important.
- **Tit-for-tat incentives**: the trust model handles access control; no bandwidth-based reciprocity.
- **Upload while downloading**: peers serve complete blobs via content announcement after completion. Announcing partial availability is a future optimization.
- **DHT-based provider discovery**: the system is invitation-only; providers come from `ContentProviderRegistry`.
- **Encrypted chunk storage**: separate concern (backup-space feature).
- **Cross-blob deduplication**: if several blobs share chunks (HashSeq), re-download could be avoided. Future optimization.

## SPDD Gate

Each phase requires the full SPDD cycle:

- `/spdd-reasons-canvas` before implementation
- Co-commit canvas + code
- `/spdd-code-review` after implementation

## Spec

Spec: specs/sync-reconciliation.md § "Multi-Source Download" (SYNC-005; SYNC-003 and FETCH-001 for the trust filter)

## References

- BEP 3: [The BitTorrent Protocol Specification](https://www.bittorrent.org/beps/bep_0003.html)
- iroh-blobs `GetRequest::blob_ranges` and `ChunkRanges`: `iroh_blobs::protocol`
- BLAKE3 verified streaming: [blake3 spec](https://github.com/BLAKE3-team/BLAKE3-specs)
- Analysis: `spdd/analysis/GGQPA-009-202605162300-[Analysis]-chunk-level-parallel-downloads.md`
- Current fetch path: `packages/backend/src/sync/multi_source_download.rs`, `packages/backend/src/sync/content_discovery.rs`
- Content-delivery decision: PR #131 (Story 112 C′)
