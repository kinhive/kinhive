# REASONS Canvas: Multi-Source Blob Retrieval (Story 14, Stage 4)

- **Canvas ID**: GGQPA-014-S4
- **Date**: 2026-05-16
- **Story**: User Story 14, Stage 4
- **Status**: Active

## R — Requirements

### Functional

1. When `ReadSyncManager` needs blob content, query `ContentProviderRegistry` for providers
2. Filter providers by directional trust (Story 18): only peers with `can_sync_from` grant
3. Attempt download from available trusted providers
4. Fall back to local blob store first (zero network cost if already available)
5. Verify downloaded content via BLAKE3 hash (content-addressed = tamper-proof)
6. Handle provider failures gracefully: try next provider on failure

### Non-Functional

- No performance regression for blobs already in local store
- Download failures from one provider don't block the entire sync cycle
- Observable: log which provider served each blob

## E — Entities

### New Types

- `MultiSourceDownloader` — wraps iroh-blobs `Downloader` with trust-filtered provider selection
- No new domain events (downloading is infrastructure, not domain state)

### Modified Types

- `AppState` — add `Downloader` field (created once at startup)
- `share_service::sync_read_mirror_once()` — use `MultiSourceDownloader` instead of `state.blobs.get_bytes()`

### Existing Types Used

- `ContentProviderRegistry` — provider lookup
- `TrustState` / `TrustCaps` — trust filtering
- `iroh_blobs::api::downloader::Downloader` — iroh-blobs download API
- `iroh_blobs::GetRequest` — download request type

## A — Actions / API

### Download Flow

```mermaid
sequenceDiagram
    participant S as sync_read_mirror_once
    participant M as MultiSourceDownloader
    participant L as Local BlobStore
    participant R as ContentProviderRegistry
    participant T as TrustState
    participant D as iroh-blobs Downloader

    S->>M: get_bytes(share_id, hash)
    M->>L: get_bytes(hash)
    alt Local hit
        L-->>M: Ok(bytes)
        M-->>S: Ok(bytes)
    else Local miss
        M->>R: providers_for(share_id, hash)
        R-->>M: Vec<NodeId>
        M->>T: filter by can_sync_from trust
        T-->>M: Vec<NodeId> (trusted only)
        alt Has providers
            M->>D: download(GetRequest::all(hash), trusted_providers)
            D-->>M: Ok(bytes)
            M-->>S: Ok(bytes)
        else No providers
            M-->>S: Err(NoProvidesAvailable)
        end
    end
```

### No New HTTP Endpoints

This is an internal infrastructure change. The existing sync flow uses multi-source downloading transparently.

## S — State Transitions

No domain state changes. The `ContentProviderRegistry` is updated during manifest fetch (already implemented in Stage 3). Provider selection is a read-only query.

## O — Observability

- `tracing::debug!` — log provider selection: "downloading {hash} from {provider} (of {total} available)"
- `tracing::info!` — log download completion: "blob {hash} fetched from {provider} in {duration}"
- `tracing::warn!` — log provider failure: "provider {node_id} failed for {hash}: {error}"
- Content provider stats already exposed via `/api/contentProviders`

## N — Non-Goals / Scope Out

- Parallel chunk downloads from multiple providers simultaneously (Stage 6)
- Bandwidth-aware scheduling (Stage 6)
- Provider reputation/ranking (future)
- Download progress reporting per-provider (Stage 6)

## S — Safeguards

- **BLAKE3 verification**: iroh-blobs verifies content hash on download — no manual check needed
- **Trust gating**: Only peers with `can_sync_from` grant are used as providers
- **Local-first**: Always check local store before network — no unnecessary downloads
- **Graceful degradation**: If all providers fail, blob is marked as unavailable (not crash)
- **No new attack surface**: Uses existing iroh-blobs download protocol (ALPN)
