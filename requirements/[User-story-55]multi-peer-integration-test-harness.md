# User Story 55: Multi-Peer Integration Test Harness for Download Tests

## Status

- State: Defined
- Readiness: Ready (existing TestNode harness proven in e2e_backend_multi_app.rs, extension path clear)

## Story

As a developer writing integration tests for multi-source download and content announcement,
I want a reusable multi-peer test harness that stands up N in-process Iroh nodes with trust grants,
so that tests can verify actual blob transfers between peers without mocking the network layer.

## Problem

Tests in `multi_source_download.rs` verify trust filtering, provider registry, and error paths, but cannot test actual blob downloads because they use a single node. The test file's header explicitly notes: _"Tests cannot exercise actual network downloads (would need multi-peer harness)."_ Testing real download scenarios requires:

1. Multiple Iroh endpoints that can connect to each other on loopback
2. Trust grants established between peers
3. Content registered and available on provider nodes
4. Blob transfer via the full `get_bytes_multi_source` path

## Current State

`TestNode` in `tests/common/support.rs` already provides single-node setup with endpoint, blob store, and HTTP app. `e2e_backend_multi_app.rs` demonstrates multi-node patterns (owner + joiner) for ticket/join flows. The gap is a purpose-built helper for download-specific scenarios.

## Acceptance Criteria

- [ ] `TestDownloadCluster` helper struct that creates N `TestNode` instances with mutual trust grants
- [ ] Helper to ingest a blob into one node's store and register it in `ContentProviderRegistry` on another
- [ ] Test: 2 providers, 1 consumer — consumer downloads blob from provider via `get_bytes_multi_source`
- [ ] Test: 3 providers registered, 1 fails (shut down) — consumer still downloads from remaining 2
- [ ] Test: blob downloaded from remote is announced to other peers (batch announcement flow)
- [ ] Test: provider without `can_sync_from` trust is skipped, trusted provider serves the blob
- [ ] All tests use real Iroh endpoints on loopback (no mocks)
- [ ] `TestDownloadCluster::close()` cleanly shuts down all nodes

## Technical Notes

- Use `iroh::RelayMode::Disabled` (loopback only) as `TestNode` already does
- Each node needs a unique `FsStore` directory (tempdir per node)
- Trust grants via `emit_strict` (already demonstrated in `TestDownloadState`)
- Content ingestion via `store.add_bytes(data).temp_tag().await`
- Provider registration via `content_providers.register(space, hash, node_id)`
- Consider extracting shared helpers from `TestDownloadState` and `TestNode` into a unified module

## Dependencies

- Story 14 (multi-source download — Done)
- Story 18 (directional trust — Done)

## Scope Out

- Cross-machine networking (relay, NAT traversal) — loopback only
- Chunk-level parallel downloads (Story 54) — whole-blob only
- Performance benchmarks — correctness only
