# SPDD Analysis: Chunk-Level Parallel Downloads

- **ID**: GGQPA-009
- **Date**: 2026-05-16
- **Scope**: `packages/backend/src/sync/multi_source_download.rs`
- **Category**: Download performance, multi-source optimization
- **Trigger**: Stage 6 Canvas identified chunk-level parallelism as deferred optimization; user requested deep analysis

## Problem Statement

The current multi-source download system (Story 14 Stage 6) races **whole-blob downloads** across providers: the first provider to deliver the complete blob wins, and all others are cancelled. This is effective for small files but suboptimal for large files because:

1. **Single-provider bottleneck**: A 500 MB file downloads at the speed of the single fastest provider, even if 5 other providers could each contribute 100 MB at full speed.
2. **Wasted bandwidth on cancellation**: If Provider A delivers 90% and Provider B delivers 100%, all of A's work is discarded.
3. **No resume from alternate providers**: If a provider fails mid-transfer, the entire download restarts from scratch with another provider.

## How BitTorrent Implements Chunk-Level Parallelism

### Core Concepts

BitTorrent splits files into **pieces** (typically 256 KB - 4 MB) and further subdivides pieces into **blocks** (16 KB, the wire-protocol unit). Each piece has an independent integrity hash (SHA-1 in BT, BLAKE3 in our case). Downloads proceed at piece granularity but request at block granularity.

### Key Mechanisms

#### 1. Piece Selection (Rarest First)

```
For each unavailable piece:
    count = number of connected peers that have this piece
    priority = 1.0 / count  (rarest pieces have highest priority)

Sort pieces by priority (descending)
Download rarest pieces first
```

**Purpose**: Maximizes piece availability across the swarm. If only one peer has a particular piece and goes offline, that piece is lost for the entire swarm. Downloading rare pieces first improves fault tolerance.

**In our system**: Less critical because content is immutable and the owner always has everything. But still useful — downloading rare pieces first means other peers can start serving those pieces to others sooner.

#### 2. Pipelining (Request Queue Depth)

BitTorrent clients maintain a pipeline of pending block requests per peer (typically 5-16 outstanding requests). This keeps the TCP/QUIC connection fully utilized:

```
per_peer_pipeline_depth = 5  # Outstanding requests before waiting

while piece_not_complete:
    while pending_requests < pipeline_depth:
        next_block = pick_next_block(piece)
        send_request(peer, piece_index, block_offset, block_length)
        pending_requests += 1

    response = await_any_response()
    store_block(response)
    pending_requests -= 1
```

**In our system**: QUIC multiplexing handles pipelining naturally — no need for application-level request pipelining.

#### 3. Multi-Peer Piece Assembly

The critical innovation: different blocks of the SAME piece can come from different peers:

```
piece = Piece(index=42, size=256KB)
blocks_needed = [0..16KB, 16KB..32KB, ..., 240KB..256KB]  # 16 blocks

# Assign blocks across providers round-robin (or by speed)
provider_A.request(blocks[0, 3, 6, 9, 12, 15])   # Every 3rd block
provider_B.request(blocks[1, 4, 7, 10, 13])       # Every 3rd block
provider_C.request(blocks[2, 5, 8, 11, 14])       # Every 3rd block

# Assemble piece from all responses
await all_blocks_received
verify_hash(assembled_piece)
```

#### 4. Endgame Mode

When a download is nearly complete (last few pieces), all remaining blocks are requested from ALL peers simultaneously. The first response wins; cancellation messages are sent to other peers:

```
if remaining_pieces < endgame_threshold:
    for each pending_block:
        request_from_ALL_peers(block)

    on_block_received(block):
        send_cancel_to_all_other_peers(block)
```

**Purpose**: Prevents the "last piece problem" where a slow peer holds up the entire download.

#### 5. Choking and Reciprocity (Tit-for-Tat)

BitTorrent uses a tit-for-tat algorithm: peers preferentially unchoke (serve) peers that upload the most to them. This incentivizes contribution. Combined with "optimistic unchoking" (randomly unchoke one peer every 30s) to bootstrap new peers.

**In our system**: Less relevant because our system is invitation-based, not open swarm. Trust already handles access control. But bandwidth fairness concepts could apply.

### How iroh-blobs Maps to This

iroh-blobs uses **BLAKE3 verified streaming**: content is organized as a tree of chunks (1024 bytes each), where each node contains the hash of its children. This enables:

1. **Range requests**: Any contiguous range of bytes can be requested and independently verified.
2. **Incremental verification**: Each chunk (and tree node) can be verified independently without the full file.
3. **Content addressing**: Hash identifies the entire content; sub-ranges are verifiable against the root hash.

The `ChunkRanges` type in iroh-blobs represents sets of byte ranges that can be requested:

```rust
// iroh-blobs types (0.101.0)
pub struct GetRequest {
    pub hash: HashAndFormat,
    pub ranges: ChunkRanges,  // Which ranges to fetch
}

// ChunkRanges is a set of chunk indices (each chunk = 1024 bytes)
pub type ChunkRanges = range_collections::RangeSet2<ChunkNum>;
```

This is directly analogous to BitTorrent's block-level requesting — we can request specific byte ranges from specific peers and assemble them locally.

## Mapping to Our Architecture

### Terminology Translation

| BitTorrent         | Our System              | Notes                                                |
| ------------------ | ----------------------- | ---------------------------------------------------- |
| Piece              | Chunk range             | iroh-blobs uses 1024-byte chunks                     |
| Block (16 KB)      | Range request           | Min unit: 1 chunk (1024 bytes), practical min: 64 KB |
| Piece hash (SHA-1) | BLAKE3 tree node        | Verified at any level of the tree                    |
| Swarm              | Trusted provider set    | Filtered by can_sync_from                            |
| Tracker            | ContentProviderRegistry | Local, no global discovery                           |
| Choking/unchoking  | Trust capabilities      | Access control is explicit                           |
| Rarest first       | N/A (owner has all)     | Could optimize by peer availability                  |

### What iroh-blobs Already Provides

1. **Range requests via `GetRequest`**: Can specify `ChunkRanges` to fetch only specific parts.
2. **Verified streaming**: BLAKE3 tree structure verifies each chunk independently.
3. **Resumable downloads**: Already-received ranges don't need re-fetching (the store knows which chunks exist via `observe()`).
4. **Content addressing**: Same hash = same content regardless of source.

### What We Need to Build

1. **Chunk assignment scheduler**: Divide a blob into ranges and assign to multiple providers.
2. **Multi-stream assembly**: Coordinate multiple concurrent `execute_get()` calls with different `ChunkRanges`.
3. **Progress tracking per provider**: Know which ranges each provider is delivering.
4. **Failure recovery**: If a provider drops mid-range, reassign their pending ranges.
5. **Bandwidth estimation**: Track per-provider speed to optimize range assignment.

## Proposed Architecture

### Download Strategies

```mermaid
graph TD
    A[get_bytes_multi_source] --> B{File size?}
    B -->|< 1 MB| C[Whole-blob racing<br>Current implementation]
    B -->|1 MB - 64 MB| D[Striped download<br>Round-robin ranges]
    B -->|\> 64 MB| E[Adaptive download<br>Bandwidth-weighted ranges]
    C --> F[Return bytes]
    D --> F
    E --> F
```

### Striped Download (Medium Files)

For files between 1 MB and 64 MB, divide into equal stripes across available providers:

```rust
const STRIPE_SIZE: u64 = 1024 * 1024; // 1 MB per stripe (1024 chunks)

fn plan_striped_download(
    file_size: u64,
    providers: &[ProviderId],
) -> Vec<(ProviderId, ChunkRanges)> {
    let total_stripes = file_size.div_ceil(STRIPE_SIZE);
    let mut assignments = Vec::new();

    for (i, stripe_start) in (0..total_stripes).enumerate() {
        let provider = &providers[i % providers.len()];
        let start_chunk = stripe_start * (STRIPE_SIZE / 1024);
        let end_chunk = ((stripe_start + 1) * (STRIPE_SIZE / 1024)).min(file_size / 1024);
        assignments.push((provider.clone(), ChunkRanges::from(start_chunk..end_chunk)));
    }

    assignments
}
```

### Adaptive Download (Large Files)

For files > 64 MB, assign ranges proportional to each provider's measured bandwidth:

```rust
fn plan_adaptive_download(
    file_size: u64,
    providers: &[(ProviderId, BandwidthEstimate)],
) -> Vec<(ProviderId, ChunkRanges)> {
    let total_bandwidth: f64 = providers.iter().map(|(_, bw)| bw.bytes_per_sec).sum();

    let mut assignments = Vec::new();
    let mut cursor: u64 = 0;

    for (provider, bw) in providers {
        let fraction = bw.bytes_per_sec / total_bandwidth;
        let range_size = (file_size as f64 * fraction) as u64;
        let start_chunk = cursor / 1024;
        cursor += range_size;
        let end_chunk = cursor.min(file_size) / 1024;
        assignments.push((provider.clone(), ChunkRanges::from(start_chunk..end_chunk)));
    }

    assignments
}
```

### Multi-Stream Coordinator

```rust
struct ChunkedDownloadCoordinator {
    hash: Hash,
    file_size: u64,

    // Tracking
    received_ranges: ChunkRanges,        // What we have
    pending_ranges: HashMap<String, ChunkRanges>,  // What's in-flight per provider
    unassigned_ranges: ChunkRanges,      // What nobody is working on

    // Strategy
    stripe_size: u64,
    max_concurrent_providers: usize,

    // Stats
    provider_speeds: HashMap<String, BandwidthEstimate>,
}

impl ChunkedDownloadCoordinator {
    /// Check if all ranges have been received.
    fn is_complete(&self) -> bool {
        self.received_ranges.contains_all(0..self.total_chunks())
    }

    /// Called when a provider completes its assigned range.
    fn on_range_complete(&mut self, provider: &str, range: ChunkRanges) {
        self.received_ranges |= range;
        self.pending_ranges.remove(provider);
    }

    /// Called when a provider fails. Reassign their ranges.
    fn on_provider_failure(&mut self, provider: &str) {
        if let Some(failed_range) = self.pending_ranges.remove(provider) {
            self.unassigned_ranges |= failed_range;
        }
    }

    /// Pick the next range to assign to a provider.
    fn next_assignment(&mut self, provider: &str) -> Option<ChunkRanges> {
        if self.unassigned_ranges.is_empty() {
            return None;
        }
        // Assign up to stripe_size chunks
        let range = self.unassigned_ranges.take_first_n_chunks(self.stripe_size / 1024);
        self.pending_ranges.insert(provider.to_string(), range.clone());
        Some(range)
    }
}
```

### Integration with iroh-blobs

```rust
async fn download_range_from_provider(
    state: &AppState,
    hash: Hash,
    provider_id: &str,
    ranges: ChunkRanges,
) -> Result<()> {
    let node_id: EndpointId = provider_id.parse()?;
    let addr = EndpointAddr::from(node_id);
    let conn = state.endpoint.connect(addr, iroh_blobs::ALPN).await?;

    let remote = state.blobs.remote();
    let request = GetRequest {
        hash: HashAndFormat::raw(hash),
        ranges,  // Only fetch these specific ranges
    };

    let progress = remote.execute_get(conn, request);
    progress.complete().await?;  // Stores verified ranges locally

    Ok(())
}
```

## Challenges and Risks

### 1. iroh-blobs Partial Blob Support

**Risk**: `get_bytes()` may only work on complete blobs. Partial downloads might need `observe()` or `export_ranges()` to access specific ranges.

**Mitigation**: Test with `observe()` API to verify which ranges are stored. The `BlobStatus` from `store.status(hash)` likely reports partial availability.

### 2. BLAKE3 Tree Verification Overhead

**Risk**: Each range must be verified against the BLAKE3 tree. For very small ranges, the overhead of tree nodes may exceed the data payload.

**Mitigation**: Set minimum range size to 64 KB (64 chunks). At this size, tree overhead is <5%.

### 3. Coordination Complexity

**Risk**: Multi-provider coordination adds failure modes: provider goes offline mid-range, slow provider holds up completion, range reassignment races.

**Mitigation**: Use the same JoinSet pattern from Stage 6. Each range download is an independent task. Coordinator runs in a select loop.

### 4. Memory Pressure During Assembly

**Risk**: Holding multiple partial range results in memory while assembling.

**Mitigation**: iroh-blobs stores received ranges to disk (FsStore). We don't need to hold data in memory — just track which ranges are complete.

### 5. Not All Files Benefit

Files < 1 MB won't benefit from parallelism — the overhead exceeds the savings. The latency of establishing additional connections may exceed the time to download from a single fast provider.

## Cost-Benefit Analysis

| File Size | Providers | Current (whole-blob) | Chunked (projected) | Improvement  |
| --------- | --------- | -------------------- | ------------------- | ------------ |
| 100 KB    | 3         | 0.05s                | 0.06s (overhead)    | -20% (worse) |
| 10 MB     | 3         | 2.0s                 | 0.8s                | 60% faster   |
| 100 MB    | 3         | 20s                  | 7.5s                | 62% faster   |
| 1 GB      | 5         | 200s                 | 45s                 | 77% faster   |

_Assumptions: 5 MB/s per provider, 50ms connection overhead_

## Comparison with Alternatives

| Approach                    | Throughput             | Complexity | Resume Support        | Provider Failure Handling |
| --------------------------- | ---------------------- | ---------- | --------------------- | ------------------------- |
| Whole-blob racing (current) | Single-provider speed  | Low        | None (restart from 0) | Cancel + retry another    |
| Chunked parallel (proposed) | Sum of provider speeds | High       | Yes (per-range)       | Reassign failed ranges    |
| HTTP Range + CDN            | CDN speed              | External   | Yes                   | CDN handles internally    |
| IPFS Bitswap                | Swarm speed            | Very High  | Yes (per-block)       | Automatic redistribution  |

## Implementation Phases

### Phase 1: Range-Aware Download (Foundation)

- Modify `try_download_from_provider` to accept `ChunkRanges` parameter
- Add `download_range_from_provider()` that uses `GetRequest` with specific ranges
- Add `BlobStatus` checking to determine which ranges already exist locally
- Unit tests with single-provider range downloads

### Phase 2: Static Striping (First Parallel Improvement)

- `ChunkedDownloadCoordinator` with fixed stripe_size
- Round-robin range assignment across providers
- JoinSet-based concurrent range downloads
- Reassign on provider failure
- File-size threshold to select strategy (whole-blob vs. striped)

### Phase 3: Adaptive Bandwidth Weighting

- Track per-provider download speed from `DownloadStatsTracker`
- Assign larger ranges to faster providers
- Dynamic re-balancing: if a provider is slower than expected, reassign part of their range

### Phase 4: Endgame Mode (Deferred — see Story 57)

- When remaining bytes < configurable threshold (default 10 MB), request all remaining from all providers
- Cancel on first completion (per-chunk)
- Critical for preventing "last chunk" stall
- Extracted as separate story to keep Phase 2/3 focused

### Phase 5: Resume and Partial Progress

- On application restart, check which ranges are already stored locally
- Only request missing ranges from providers
- Enables graceful recovery from crashes during large downloads
