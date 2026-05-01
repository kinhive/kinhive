# Separate Business Logic from HTTP Handlers

## Context
- Handlers in `handlers/*.rs` and `peer_api.rs` (~1,880 lines) mix HTTP concerns (request parsing, response building, status codes) with business logic (policy evaluation, state mutations, sync orchestration).
- `handlers/shares.rs` alone is 1,154 lines — its `share_join` handler is ~360 lines of interleaved validation, side-effects, and response construction.
- This makes business rules untestable without standing up an HTTP server, and prevents reuse in non-HTTP contexts (CLI, background jobs, ALPN handlers).

## Goal
Introduce a `services/` layer between handlers and persistence. Each service module owns one domain's business rules and is callable without HTTP context.

```mermaid
flowchart LR
    H[handlers/*<br/>HTTP parsing + response] --> S[services/*<br/>Business rules + orchestration]
    S --> P[Persistence<br/>ticket_store, mirror_state, ...]
    S --> I[Infrastructure<br/>iroh, fs, sync]
```

## Phase 1: Extract share service
- [ ] Create `services/share_service.rs` with:
  - `create_share(state, name, root_path) -> Result<Share>`
  - `remove_share(state, share_id) -> Result<()>`
  - `list_shares(state) -> Result<Vec<Share>>`
  - `get_sync_progress(state, share_id) -> Result<ShareSyncProgressResponse>`
- [ ] Slim `handlers/shares.rs` share CRUD handlers to: parse input → call service → map result to HTTP response
- [ ] Move doc-reading helpers (`read_meta`, `read_doc_string_key`, `fetch_meta_sizes`) to `services/share_service.rs`

## Phase 2: Extract ticket service
- [ ] Create `services/ticket_service.rs` with:
  - `issue_ticket(state, input) -> Result<TicketResponse>` — ticket generation, Cedar policy creation, entitlement provisioning
  - `revoke_ticket(state, id) -> Result<()>`
  - `update_constraints(state, id, constraints) -> Result<()>`
  - `list_issued(state) -> Result<Vec<IssuedTicketRecord>>`
  - `list_joined(state) -> Result<Vec<JoinedTicketRecord>>`
- [ ] Slim `handlers/tickets.rs` to HTTP-only concerns

## Phase 3: Extract join service (see also backend-share-join-pipeline.md)
- [ ] Create `services/join_service.rs` with:
  - `join_share(state, ticket, entitlement_id, root_path) -> Result<Share>` — the full pipeline
  - Internally calls validation steps, import, sync, trust setup, consumption
- [ ] `handlers/shares.rs::share_join` becomes a thin HTTP adapter

## Phase 4: Extract peer service
- [ ] Create `services/peer_service.rs` with:
  - `list_peers(state) -> Result<Vec<PeerSessionResponse>>`
  - `revoke_peer(state, peer_id) -> Result<PeerRevokeResponse>`
  - `update_grant(state, input) -> Result<PeerGrantResponse>`
  - `revoke_share_peer(state, input) -> Result<()>`
  - `list_share_peers(state, share_id) -> Result<Vec<SharePeerResponse>>`
- [ ] Slim `peer_api.rs` handlers

## Phase 5: Extract entitlement service
- [ ] Create `services/entitlement_service.rs` with:
  - `revoke_entitlement(state, entitlement_id) -> Result<()>`
  - `list_entitlements(state, ticket_id) -> Result<Vec<EntitlementRecord>>`

## Module structure after extraction

```
src/
├── handlers/          # HTTP-only: parse request, call service, build response
│   ├── mod.rs
│   ├── meta.rs        # (stays thin — already mostly HTTP)
│   ├── shares.rs      # → calls services/share_service + services/join_service
│   ├── tickets.rs     # → calls services/ticket_service
│   └── entitlements.rs # → calls services/entitlement_service
├── services/          # Business logic: validation, orchestration, domain rules
│   ├── mod.rs
│   ├── share_service.rs
│   ├── ticket_service.rs
│   ├── join_service.rs
│   ├── peer_service.rs
│   └── entitlement_service.rs
├── peer_api.rs        # → calls services/peer_service (or move handlers into handlers/)
└── ...
```

## Guidelines
- Services take `&AppState` (or specific stores), never `axum::extract::*` types
- Services return domain `Result<T>` types, never `Json<T>` or HTTP status codes
- Handlers convert `AppError` to HTTP responses (already done via `IntoResponse`)
- Services are unit-testable with real `TempDir` + SQLite (no HTTP layer needed)
- Move `peer_api.rs` handlers into `handlers/peers.rs` for consistency

## Acceptance Criteria
- [ ] No business logic in handler functions (handlers are < 15 lines each, except for request validation)
- [ ] Each service function has at least one unit test
- [ ] All existing integration tests pass unchanged
- [ ] `handlers/shares.rs` under 200 lines
- [ ] `cargo clippy` and `cargo fmt` clean
