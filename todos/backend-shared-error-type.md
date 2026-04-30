# Introduce Shared AppError Type for Backend Handlers

## Context
- Every handler has its own `.map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(ErrorResponse { error: e.to_string() })))` boilerplate.
- The pattern is repeated across `lib.rs`, `peer_api.rs`, and `ticket_store.rs`.
- An `AppError` type implementing axum's `IntoResponse` would eliminate ~30% of handler code and standardize error formatting.
- This also enables consistent error logging at a single point.

## Phase 1: Define error type
- [ ] Create `error.rs` with `AppError` enum covering common variants: `Internal(anyhow::Error)`, `NotFound(String)`, `BadRequest(String)`, `Forbidden(String)`
- [ ] Implement `IntoResponse` for `AppError` mapping variants to appropriate HTTP status codes + JSON `ErrorResponse` body
- [ ] Implement `From<anyhow::Error>` and other common `From` impls

## Phase 2: Migrate handlers
- [ ] Convert handlers in `lib.rs` to return `Result<impl IntoResponse, AppError>`
- [ ] Convert handlers in `peer_api.rs`
- [ ] Convert handlers in any newly-extracted handler modules (coordinate with handler extraction TODO)
- [ ] Replace inline `.map_err(...)` chains with `?` operator

## Phase 3: Verify
- [ ] All existing tests pass without modification
- [ ] Error response JSON shape is unchanged (`{ "error": "..." }`)
- [ ] `cargo clippy -- -D warnings` clean

## Acceptance Criteria
- [ ] Single `AppError` type used by all handlers
- [ ] No inline `map_err` → `(StatusCode, Json(ErrorResponse))` patterns remain
- [ ] HTTP status codes and response bodies unchanged (backwards compatible)
