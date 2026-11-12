## 2026-11-12 — fix(backend): prune departed peers from AuthHook connection registry

- Scope: `packages/backend/src/auth.rs`, `packages/backend/tests/auth_hook.rs`, `specs/authorization.md`
- Why lightweight: targeted memory-bound bugfix in `AuthHook::track_connection` and `AuthHook::live_connections` where departed ephemeral `EndpointId`s in default `AuthMode::Open` left dead/empty `HashMap` entries in `AuthHook::connections` for the lifetime of the process
- Risk check: internal `WeakConnectionHandle` bookkeeping inside `AuthHook`; no API, wire, or policy changes
- Follow-up: none
