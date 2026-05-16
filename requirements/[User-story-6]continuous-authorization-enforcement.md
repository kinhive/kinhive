# User Story 6: Continuous Authorization Enforcement Across the Full Stack

## Status

- State: Partial
- Readiness: Phases 1–3 complete, Phase 4 (HTTP auth) deferred, Phase 5 removed (all docs read-only)
- Priority: High (security concern)
- Related: Story 24 (active peer disconnection — Done, implements the "close QUIC connection on revoke" gap from Phase 1)
- Implementation notes:
  - Phase 1 revocation cascade fully event-sourced (grant revoke → sync stop → whitelist removal)
  - QUIC connection close implemented via Story 24 (`disconnect_peer()` on revocation)
  - Periodic enforcement loop runs every configurable interval (Story 27: `AUTH_ENFORCEMENT_INTERVAL_SECS`, default 10s)
  - Phase 2: enforcement loop + read-sync pre-cycle auth check both re-evaluate Cedar policies with `currentTimestamp` — catches time-based denials. Pre-cycle check uses 30s TTL cache to avoid redundant evaluations.
  - Phase 3: Blob-level auth implemented via iroh-blobs `EventSender` with `RequestMode::Intercept`. `BlobShareIndex` maps blob hashes → share IDs; populated during sync. Background auth loop checks peer grants before serving each blob. Fails open for unknown hashes (internal/metadata blobs).
  - Phase 4: HTTP auth middleware deferred (localhost-only binding)
  - Phase 5: **Removed** — all joins are now read-only (Story 32: invites always create Read capability). No write-capable joiners exist in production.

## Summary

As a share owner, I want all authorization checks to be enforced continuously (not just at join time) so that revoking a peer's access immediately stops their ability to read or write my shared content.

## Problem Statement

Currently, Cedar policies and entitlement checks are evaluated **only at join time**. Once a peer has joined a share, they maintain access indefinitely — even if their entitlement expires, their grant is revoked, or their Cedar policy would now deny access. This creates a window where revoked peers continue syncing.

### Specific Gaps

1. **Grant revocation doesn't disconnect**: Revoking a peer's grant removes the database record but doesn't terminate the active QUIC connection or abort running sync tasks
2. **Cedar policy never re-evaluated**: Time-based constraints (`ExpiresAfter`) are only checked at join — a peer that joined at T=0 with a 1-hour window continues syncing at T=2h
3. **No per-entry source validation**: During read-sync, entries from the iroh-docs manifest are applied without verifying the writing peer still has valid Write authorization
4. **Blob serving is share-agnostic**: iroh-blobs serves any blob to any connected peer regardless of which share the blob belongs to
5. **HTTP API is unauthenticated**: All mutation endpoints (revoke, grant, create, remove) have no caller identity verification
6. **No connection lifecycle management**: Long-running sync connections are never re-authenticated

## Acceptance Criteria

### Phase 1: Revocation Takes Effect (Critical)

- [x] When a peer's grant is revoked via `POST /api/peers/revokeShare`, the backend **immediately**:
  - Removes the peer from the AuthHook whitelist for that share
  - Aborts any active read-sync background task fetching from that peer
  - ~~Closes the QUIC connection to that peer~~ (blocked: Iroh 0.98.x has no per-peer connection close API; existing connections continue until next handshake attempt)
- [x] When a ticket is revoked via `POST /api/tickets/revoke`, all peers that joined via that ticket's entitlements are disconnected (cascade)
- [x] Integration test: revoke a peer mid-sync → verify sync stops and no more entries are applied (see `revoke_peer_share_stops_sync_task` in api.rs)

### Phase 2: Periodic Re-Validation (High)

- [x] Read-sync background task re-evaluates the peer's Cedar policy **before each sync cycle** (not per-entry, but per-cycle — typically every few seconds). Results cached with 30s TTL via `is_share_still_authorized()`.
- [x] If re-evaluation denies access (e.g., `ExpiresAfter` elapsed), the sync task stops itself and records an `EntitlementExpired` activity event (via `enforce_authorization_once` 10s loop)
- [x] The `after_handshake` AuthHook checks that the peer has **any active grant** in the projection store (not just whitelist). Per-share grant verification is architecturally limited: iroh-docs/blobs ALPNs are generic (not per-document), so the handshake has no share context. Global grant check provides defence-in-depth alongside the per-cycle Cedar re-evaluation.
- [x] Integration test: join with 60s `ExpiresAfter` → verify sync stops after ~60s without manual revocation (see `enforce_authorization_once` test in api.rs)

### Phase 3: Blob-Level Authorization (Medium)

- [x] iroh-blobs `EventSender` with `RequestMode::Intercept` checks authorization before serving each blob (`blob_auth.rs`)
- [x] `BlobShareIndex` (`HashMap<Hash, HashSet<String>>`) maps blob hashes to share IDs that reference them
- [x] On blob request: `check_blob_access()` verifies the requesting peer has a grant for at least one share referencing that hash
- [ ] Integration test: peer with grant for share A cannot fetch blobs that only appear in share B (deferred — requires multi-peer test harness)

### Phase 4: HTTP API Authentication (Medium — Deferred)

> **Deferral rationale**: The backend HTTP API is served via localhost-only Express proxy (packages/web/src/server.mts). The backend never binds to a network interface directly. Adding Bearer token auth would require: (1) token passing through the Express proxy, (2) updating all integration tests to include auth headers, (3) E2E test infrastructure changes. The security benefit is minimal for localhost-only binding. This phase should be implemented when the backend is exposed directly to a network (e.g., Docker deployments, remote access scenarios).

- [ ] All mutation endpoints require a local authentication token (generated at startup, stored in `{data_dir}/api_token`)
- [ ] `Authorization: Bearer <token>` header required for POST endpoints
- [ ] GET endpoints (list/info) may remain unauthenticated if binding to localhost only
- [ ] If the HTTP listener is bound to `0.0.0.0`, ALL endpoints require authentication
- [ ] Startup logs warn if binding to non-localhost without auth enabled

### Phase 5: Write Entry Validation — **REMOVED**

> **Rationale**: As of Story 32, all joins are read-only. Invites always create Read capability; the `shareTicket` endpoint (which could issue Write tickets) has been removed from production. Since no joiner can have Write capability, there is no need to validate writing AuthorIds. The owner is the sole writer to their own documents.
>
> If Write capability sharing is reintroduced in the future, this phase should be revived as a new story.

## Technical Context

### Current Authorization Flow (Join-Time Only)

```mermaid
sequenceDiagram
    participant Joiner
    participant Owner

    Joiner->>Owner: QUIC connect + TLS handshake
    Owner->>Owner: AuthHook.after_handshake() — whitelist check ✅
    Joiner->>Owner: EntitlementClaim ALPN
    Owner->>Owner: Cedar policy evaluation ✅
    Owner->>Owner: Bind entitlement + create grant ✅

    Note over Joiner,Owner: From here: NO more auth checks

    Joiner->>Owner: iroh-docs sync (entries flow freely)
    Joiner->>Owner: iroh-blobs requests (any hash served)
    Note over Joiner: Even after grant revoked...
    Joiner->>Owner: ...sync continues until connection drops
```

### Target Authorization Flow (Continuous)

```mermaid
sequenceDiagram
    participant Joiner
    participant Owner

    Joiner->>Owner: QUIC connect + TLS handshake
    Owner->>Owner: AuthHook.after_handshake() — per-share grant check ✅

    Joiner->>Owner: EntitlementClaim ALPN
    Owner->>Owner: Cedar policy evaluation ✅
    Owner->>Owner: Bind entitlement + create grant ✅

    loop Every sync cycle
        Owner->>Owner: Re-evaluate Cedar policy for this peer ✅
        alt Policy still allows
            Joiner->>Owner: iroh-docs sync (entries flow)
            Joiner->>Owner: iroh-blobs request (blob in granted share only) ✅
        else Policy denies (expired/revoked)
            Owner->>Owner: Abort sync task ✅
            Owner->>Joiner: Close QUIC connection ✅
            Owner->>Owner: Log EntitlementExpired activity ✅
        end
    end

    Note over Owner: On manual revocation:
    Owner->>Owner: POST /api/peers/revokeShare
    Owner->>Owner: Immediately abort sync + close connection ✅
```

## Files Likely Affected

- `packages/backend/src/auth.rs` — per-share grant check in AuthHook, connection closure API
- `packages/backend/src/handlers/shares.rs` — sync loop re-validation hook
- `packages/backend/src/sync/progress.rs` — sync task abort on revocation
- `packages/backend/src/peer_grant_store.rs` — revocation event emission
- `packages/backend/src/entitlement_claim.rs` — AuthorId→NodeId mapping
- `packages/backend/src/lib.rs` — blob protocol wrapper, HTTP auth middleware
- `packages/backend/src/handlers/join_pipeline.rs` — record AuthorId mapping at claim time

## Out of Scope

- Per-key (path-level) Write restrictions — deferred to future Cedar policy extensions
- End-to-end encryption of blob content — deferred to backup space feature
- Distributed revocation propagation (telling other peers about revocations) — deferred

## Dependencies

- No external dependency changes expected
- iroh-blobs protocol handler may need wrapping (investigate `BlobsProtocol::new` authorization hook parameter)
- Cedar schema may need new action types beyond "Join" (e.g., "Sync", "FetchBlob")
