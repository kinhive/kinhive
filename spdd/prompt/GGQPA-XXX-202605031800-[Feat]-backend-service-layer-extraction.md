# Backend Service Layer Extraction — REASONS Canvas

## Requirements

Extract business logic from HTTP handlers into a dedicated `services/` layer, following the handler↔service boundary defined in `.github/instructions/services.instructions.md`:

- **Phase A**: Create `services/` scaffold + `peer_service.rs` (extract from `peer_api.rs`)
- **Phase B**: Create `share_service.rs` (extract sync orchestration from `handlers/shares.rs`)
- **Phase C**: Create `domain/space.rs` (Space domain aggregate type)
- **Phase D**: Move persistence modules into `store/` directory
- **Phase E**: Create `protocol/` directory for non-HTTP protocol handlers

Motivation: `handlers/shares.rs` is 1000+ lines mixing HTTP parsing with business logic. Peer revocation logic is embedded in handlers, making it impossible to invoke from background tasks or protocol handlers (needed for continuous auth — see User Story 6).

## Entities

```mermaid
classDiagram
direction TB

class PeerService {
    +revoke_peer(state, peer_id) Result~PeerRevocationResult~
    +revoke_peer_share(state, peer_id, share_id) Result~bool~
    +update_peer_grant(state, peer_id, share_id, cap) Result~StoredPeerGrant~
}

class PeerRevocationResult {
    +peer_id: String
    +revoked: bool
    +grants_removed: usize
    +whitelist_removed: bool
    +trust_removed: bool
}

class AppState {
    +endpoint: Endpoint
    +docs: Arc~DocsApi~
    +blobs: BlobsStore
    +auth: AuthHook
    +ticket_store: Arc~SqliteTicketStore~
    +trusted_peers: Arc~TrustedPeersStore~
    +read_sync: Arc~ReadSyncManager~
    +activity_store: Arc~Mutex~ActivityStore~~
}

PeerService ..> AppState : uses
PeerService ..> PeerRevocationResult : returns
```

## Architecture

```mermaid
flowchart LR
    H["handlers/\npeer_api.rs\nHTTP parsing + response"] --> S["services/\npeer_service.rs\nBusiness rules"]
    S --> P["Persistence\nticket_store\ntrusted_peers"]
    S --> A["Auth\nauth.rs whitelist"]
    S --> ACT["Activity\nactivity_store"]
```

## Norms

- Services accept `&AppState` (or specific stores) and return domain `Result<T, AppError>`
- No `axum::extract::*`, `Json<T>`, or HTTP status codes in service signatures
- Domain errors propagate up; handlers convert to HTTP responses
- One service per domain (peer_service for peer listing, revocation, grant management)
- Services are `pub(crate)` — only accessible within the backend crate

## Safeguards

- All existing tests must pass unchanged after extraction
- No behavioral changes — pure mechanical refactor
- Handler public API signatures remain identical (same HTTP contracts)
- OpenAPI schema regeneration must produce identical output

## Examples

### Before (business logic in handler)

```rust
pub async fn peer_revoke(
    State(state): State<Arc<AppState>>,
    Json(input): Json<PeerRevokeInput>,
) -> Result<Json<PeerRevokeResponse>, AppError> {
    let peer_id = iroh::EndpointId::from_str(&input.peer_id)
        .map_err(|_| AppError::bad_request("invalid peer id"))?;
    let removed_trusted = state.trusted_peers.remove(peer_id).await
        .map_err(|e| AppError::internal(...))?;
    let removed_grants = state.ticket_store.revoke_peer_grants(&input.peer_id).await.unwrap_or(0);
    let removed_auth = state.auth.revoke(peer_id);
    // ... activity recording, response building
}
```

### After (handler delegates to service)

```rust
// handler:
pub async fn peer_revoke(
    State(state): State<Arc<AppState>>,
    Json(input): Json<PeerRevokeInput>,
) -> Result<Json<PeerRevokeResponse>, AppError> {
    let result = peer_service::revoke_peer(&state, &input.peer_id).await?;
    Ok(Json(PeerRevokeResponse { peer_id: input.peer_id, revoked: result.revoked }))
}

// service:
pub async fn revoke_peer(state: &AppState, peer_id_str: &str) -> Result<PeerRevocationResult, AppError> {
    let peer_id = iroh::EndpointId::from_str(peer_id_str)
        .map_err(|_| AppError::bad_request("invalid peer id"))?;
    // ... all business logic here
}
```

## Scope

### Phase A (committed: 4fe780a)

- Create `src/services/mod.rs`
- Create `src/services/peer_service.rs` with extracted peer business logic
- Update `peer_api.rs` handlers to delegate to service
- Update `lib.rs` to declare `services` module

### Phase B (committed: 50fc29c)

- Create `src/services/share_service.rs` with extracted sync orchestration + doc helpers + share removal
- Move `sync_read_mirror_once`, `start_read_sync_background`, `start_bidirectional_sync` from handlers
- Move `read_meta`, `read_doc_string_key`, `fetch_meta_sizes` from handlers
- Move `remove_share` business logic from handler
- `handlers/shares.rs` reduced from 908 → 460 lines (49% reduction)
- Re-export sync functions from handlers for backward compatibility with lib.rs imports

### Phase C (committed: 5b83c3b)

- Create `src/domain/mod.rs` and `src/domain/space.rs`
- Introduce `Space` domain type with `NamespaceId`, `CapabilityKind`, `PathBuf`, metadata
- Add `Space::to_api_share()` conversion for HTTP responses
- Update `shares_list` handler to construct `Space` and convert to API type
- Establishes the "Space" naming convention from analysis V2

### Phase D (committed: 3092738)

- Create `src/store/mod.rs` aggregating all persistence modules
- Move 6 persistence files from `src/` to `src/store/`:
  - `activity.rs`, `entitlement_store.rs`, `mirror_state.rs`
  - `peer_grant_store.rs`, `ticket_store.rs`, `trusted_peers.rs`
- Add backward-compatible `pub use store::*` re-exports in `lib.rs`
- All internal `crate::` imports continue to work unchanged
- No behavioral changes — pure structural reorganization

### Phase E (committed: 99fa064)

- Create `src/protocol/mod.rs`
- Move `entitlement_claim.rs` from `src/` to `src/protocol/`
- Add backward-compatible `pub use protocol::entitlement_claim` re-export in `lib.rs`
- All existing `crate::entitlement_claim::` references resolve unchanged
- No behavioral changes — pure structural reorganization

### Phase F (this commit) — Consolidation Refactors

- Move `peer_api.rs` from `src/` to `src/handlers/peer_api.rs` where it belongs architecturally
- Move `ticket_policy.rs` from `src/` to `src/domain/ticket_policy.rs` (domain authorization concepts)
- Fix `include_str!` path in ticket_policy.rs for new directory depth
- Add backward-compatible `pub use` re-exports in `lib.rs` for both
- Extract `shares_list` query logic → `share_service::list_spaces()`
- Extract `share_create` business logic → `share_service::create_share()`
- Extract `share_ticket` business logic → `share_service::issue_ticket()`
- Remove unused `read_doc_string_key` re-export from handlers
- `handlers/shares.rs` further reduced from 460 → ~260 lines
