---
description: "Use when creating or modifying service modules under packages/backend/src/services/, extracting business logic from handlers, or working on the handler↔service boundary."
name: "Services Layer Guidelines"
applyTo: "packages/backend/src/services/**,packages/backend/src/handlers/**"
---

# Services Layer: Business Logic ↔ Protocol Separation

## Architecture

```mermaid
flowchart LR
    H["handlers/*\nHTTP parsing + response"] --> S["services/*\nBusiness rules + orchestration"]
    S --> P["Persistence\nticket_store, mirror_state, …"]
    S --> I["Infrastructure\niroh, fs, sync"]
```

Handlers own **protocol concerns** (request parsing, response building, status codes).
Services own **business rules** (validation, orchestration, domain logic).

## Rules

1. **Services never depend on HTTP types.**
   - No `axum::extract::*`, `Json<T>`, or HTTP status codes in service signatures.
   - Services accept `&AppState` (or specific stores) and return domain `Result<T>`.

2. **Handlers are thin adapters.**
   - Parse request → call service → map `Result` to HTTP response.
   - All validation and side-effect orchestration lives in the service.

3. **Domain errors flow up, not HTTP errors.**
   - Services return `AppError` or domain-specific error enums.
   - Handlers convert those to HTTP responses (via existing `IntoResponse` impl on `AppError`).

4. **One service per domain.**
   - `share_service` — share CRUD, doc-reading helpers, sync progress.
   - `ticket_service` — ticket generation, Cedar policy, entitlement provisioning.
   - `join_service` — the full join-share pipeline (validation → import → sync → trust → consume).
   - `peer_service` — peer listing, revocation, grant management.
   - `entitlement_service` — entitlement revocation and listing.

## Target Module Layout

```
src/
├── handlers/          # HTTP-only: parse request → call service → build response
│   ├── mod.rs
│   ├── meta.rs
│   ├── shares.rs      → services/share_service + services/join_service
│   ├── tickets.rs     → services/ticket_service
│   └── entitlements.rs → services/entitlement_service
├── services/          # Business logic: validation, orchestration, domain rules
│   ├── mod.rs
│   ├── share_service.rs
│   ├── ticket_service.rs
│   ├── join_service.rs
│   ├── peer_service.rs
│   └── entitlement_service.rs
├── peer_api.rs        → services/peer_service
└── …
```

## When Extracting a Handler

1. Identify the business logic block (everything between request parsing and response construction).
2. Move it into a function in the appropriate `services/*.rs` module.
3. Replace domain types with plain Rust types — no `Json<T>` wrappers.
4. Leave the handler as: extract → call service → map result.
5. Add a unit test for the service function (without HTTP server).

## References

- Service extraction follows SPDD workflow; track stories as `type:story` issues.
- Backend architecture: `packages/backend/README.md`
- Root guidelines: `.github/copilot-instructions.md`
