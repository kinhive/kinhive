## 2026-11-03 — fix(entitlements): cascade a per-entitlement revoke to the grant it established

- Scope: `packages/backend/src/handlers/entitlements.rs` (revoke emits `GrantRevoked`, `ReadSyncStopped`, `WhitelistRevoked` and stops sync / disconnects the peer, as `/api/tickets/revoke` does), `packages/backend/tests/api_grants.rs` (two regression tests), `specs/ticket-lifecycle.md` (§ Entitlement Revocation).
- Why lightweight: the fix reuses existing events and the cascade already used by ticket revoke and the expiry sweep; no new event, schema, or API shape.
- Risk check: whitelist removal only when the peer holds no other grant; read sync stops only when no other grantee holds the share, so sibling entitlements keep their grants and sync (asserted by `entitlement_revoke_leaves_sibling_grants_untouched`). Both new tests fail without the handler change. Gates: fmt, clippy `--tests -D warnings`, nextest 503 passed / 10 skipped, `pnpm check:spec-links`.
- Follow-up: none.
