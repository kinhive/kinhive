# Backend Norms (Rust / axum / Iroh)

## Coding Standards

- Zero clippy warnings: `cargo clippy -- -D warnings`
- Formatting: `cargo fmt --all` (enforced by CI)
- Error handling: `thiserror` for domain errors, `anyhow` for infrastructure; propagate with `?`
- Async: All I/O-bound operations use `async fn` with tokio runtime
- Serialization: `serde` with `#[derive(Serialize, Deserialize)]`
- Naming: snake_case for functions/variables, PascalCase for types, SCREAMING_SNAKE for constants

## Architecture Norms

- Handlers: thin HTTP adapters (parse → service call → response mapping)
- Services: business logic only, no HTTP types (`axum::extract::*`, `Json<T>`, status codes)
- Domain errors: services return `Result<T, AppError>` — handlers convert to HTTP
- Persistence: SQLite via rusqlite, migrations inline in store modules
- One service per domain: share_service, ticket_service, join_service, peer_service, entitlement_service

## Testing Norms

- Integration tests with real FS (`TempDir`) over mocked flows
- Tests in `packages/backend/tests/` for cross-module behavior
- Timing-resilient: avoid brittle sleeps, handle peer uncertainty
- Verification checklist: `cargo fmt --check` → `cargo clippy -D warnings` → `cargo test`
