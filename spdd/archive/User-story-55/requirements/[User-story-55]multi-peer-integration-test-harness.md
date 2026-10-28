# User Story 55: Multi-Peer Integration Test Harness for Download Tests

## Status

- State: Done
- Readiness: `TestDownloadCluster` ships at `packages/backend/tests/common/test_download_cluster.rs` and is exercised by `tests/multi_peer_download.rs` (4 acceptance tests, all green on real loopback Iroh).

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

- [x] `TestDownloadCluster` helper struct that creates N nodes (each with its own iroh `Endpoint`, blob store, ticket store, and shared `MemoryLookup` so peers resolve EndpointId → EndpointAddr without DNS or relay).
- [x] Helper to ingest a blob into one node's store and register it in `ContentProviderRegistry` on another (`TestDownloadCluster::ingest_blob_for`).
- [x] Test: 2 providers, 1 consumer — consumer downloads blob from provider via `get_bytes_multi_source` (`two_providers_one_consumer_downloads_real_bytes`).
- [x] Test: 3 providers registered, 1 shut down — consumer still downloads from remaining providers (`failover_when_one_provider_is_down`).
- [x] Test: blob downloaded from remote is announced and the receiving peer registers the consumer in its `ContentProviderRegistry` (`announce_after_download_registers_consumer_as_provider`).
- [x] Test: provider without `can_sync_from` trust is skipped, trusted provider serves the blob (`untrusted_provider_skipped_trusted_provider_succeeds`).
- [x] All tests use real Iroh endpoints on loopback (no mocks; relay disabled, address resolution via in-memory `MemoryLookup`).
- [x] `TestDownloadCluster::close()` cleanly shuts down all nodes via `iroh::protocol::Router::shutdown` and aborts the blob-auth task.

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

## Archive

- archived: 2026-10-28
