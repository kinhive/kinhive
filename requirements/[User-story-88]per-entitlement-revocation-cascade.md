# User Story 88: Per-entitlement revocation does not tear down an established grant

## Status

State: Defined
Readiness: Ready to take — measured live 2026-10-28 during the Story 13 close-out gates; fix directions in Design (cascade like /api/tickets/revoke, or document per-entitlement revoke as future-claims-only).

## Story

As an owner revoking one entitlement of a shared ticket, I want the revoked peer's access to stop,
so that revocation is enforced on live grants and not only on future claims.

## Problem

Measured live on the two-host deployment (2026-10-28):

- `POST /api/entitlements/revoke` emits only `EntitlementRevoked` (a record flip) — no
  `GrantRevoked`/`WhitelistRevoked`/read-sync-stop cascade, unlike the expiry sweep and the ticket
  revoke paths.
- The peer whose entitlement was revoked kept receiving new files 4 s and 27 s after the revocation
  (still whitelisted).
- Sibling entitlements on the same ticket are unaffected — the isolation property (Story 13) holds —
  but the revoked peer's established access is not revoked with it.

## Design

Cascade like `POST /api/tickets/revoke` (grant revoke + whitelist revoke + read sync stop), or make
the API contract and docs say explicitly that per-entitlement revoke only gates future claims.

## Acceptance Criteria

- [ ] Given a claimed entitlement, When the owner revokes it, Then the grantee's read sync stops and no new files arrive within a bounded time.
- [ ] Given sibling entitlements on the same ticket, When one is revoked, Then the siblings' grants and sync are unaffected.
- [ ] An integration test covers the cascade (today only the record flip is tested).
