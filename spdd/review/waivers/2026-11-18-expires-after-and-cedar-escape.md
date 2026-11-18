## 2026-11-18 — fix(backend): prevent ExpiresAfter overflow and escape Cedar entity IDs

- Scope: `packages/backend/src/domain/ticket_policy/cedar.rs`, `packages/backend/src/services/invite_service.rs`, `packages/backend/src/store/projection_cache/mod.rs`
- Why lightweight: Targeted bugfix and security hardening for unchecked `ExpiresAfter` duration arithmetic and unescaped Cedar policy entity ID interpolation; preserves all public wire schemas and function signatures.
- Risk check: `TicketConstraint::ExpiresAfter { duration_secs: u64 }` JSON wire schema and `TicketPolicyEngine::generate_*` infallible `-> String` signatures are unchanged; `EntityId::escaped()` delegates directly to Cedar's own `str::escape_debug()` parser contract, and overflowing durations are rejected at invite creation with `400 Bad Request` while clamping/checking safely in policy generation and projection replay.
- Follow-up: None; `POST /api/tickets/constraints` (`handlers/tickets.rs`) can optionally call `invite_service::validate_constraints` in a separate PR if early `400` rejection on constraint updates is desired.
