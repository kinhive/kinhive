# User Story 57: Endgame Mode for Chunk-Level Parallel Downloads

## Status

- State: Defined
- Readiness: Blocked (depends on Story 54 Phases 1-2)

## Story

As a user downloading large files from multiple providers,
I want the download to enter "endgame mode" when close to completion,
so that a single slow provider cannot hold up the final portion of a download.

## Problem

In chunk-level parallel downloads (Story 54), each chunk range is assigned to exactly one provider. Near the end of a download, if the provider responsible for the last few MB is slow or stalling, the entire download waits for that single provider — even though other faster providers are idle.

This is the "last piece problem" from BitTorrent: the download is 95% complete but stalls on the last 5% because only one peer has the assigned range.

## Solution: Endgame Mode

When the remaining bytes to download drop below a configurable threshold (default: 10 MB via `CHUNK_DOWNLOAD_ENDGAME_THRESHOLD_MB`), switch to endgame mode:

1. Request ALL remaining undownloaded ranges from ALL active providers simultaneously
2. The first provider to deliver each chunk wins
3. Duplicate deliveries are discarded (iroh-blobs handles idempotent chunk storage)
4. Log which provider completed each range for stats tracking

### Why MB Threshold Instead of Percentage

- Percentage-based (e.g., <10%) makes endgame trigger file-size-dependent: 10% of a 100 MB file is 10 MB, but 10% of a 10 GB file is 1 GB — far too much to duplicate across all providers
- Fixed MB threshold ensures predictable bandwidth overhead regardless of file size
- 10 MB default means at most ~10 MB of redundant transfer per download (acceptable overhead)
- Configurable to allow tuning per deployment

### How BitTorrent Does It

BitTorrent clients typically enter endgame when the number of remaining pieces drops below a small threshold (often when all remaining pieces are already requested). All remaining blocks are requested from ALL peers. On receipt, CANCEL messages are sent to other peers for completed blocks. This prevents the last-piece stall without significant bandwidth waste.

## Acceptance Criteria

- [ ] Endgame mode triggers when `remaining_bytes < endgame_threshold_mb * 1024 * 1024`
- [ ] All remaining chunk ranges are requested from ALL active providers simultaneously
- [ ] First delivery per range wins; duplicates are safely discarded
- [ ] `DownloadStatsTracker` records endgame provider contributions
- [ ] Configuration: `CHUNK_DOWNLOAD_ENDGAME_THRESHOLD_MB` env var (default: 10)
- [ ] Integration test: 3 providers, endgame triggers, download completes even if 1 provider stalls
- [ ] No thundering herd: requests bounded by available providers, not spawned infinitely
- [ ] Coordinator gracefully transitions back to normal mode if reassignment resolves the remaining ranges before endgame logic completes

## Dependencies

- Story 54 Phase 2 (Static Striped Download) — provides `ChunkedDownloadCoordinator`
- Story 55 (Multi-Peer Test Harness) — needed for meaningful integration tests

## Scope Out

- CANCEL messages to providers for completed ranges (iroh-blobs doesn't support mid-stream cancellation; rely on connection drop)
- Adaptive endgame threshold learning (always use configured value)
