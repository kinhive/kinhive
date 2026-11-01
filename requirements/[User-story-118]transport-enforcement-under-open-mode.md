# User Story 118: Decide whether revoking a peer cuts its live transport connections in Open mode

## Status

State: Defined
Readiness: Decision first — the spec statement is the deliverable, code only if the answer is "must close". The mechanism already exists (`AuthHook::disconnect_peer`, `packages/backend/src/auth.rs:129`), so the cost of either answer is small and the risk is leaving it undefined.
Related: Story 6 (enforcement sweep), Story 88 and Story 114 (what revocation cascades to), AUTH-014 baseline, `spdd/analysis/burndown-audit-2026-10-31/[Analysis]-cedar-authhook-security-review.md`.

## Story

As the owner of a share, I want the documentation to say plainly whether revoking a peer also ends its open connection, so that "revoked" means one thing to me and to the operator reading the spec.

## Problem

`AuthMode::Open` is the default (`packages/backend/src/auth.rs:9-11`), and the constructors take it without argument (`:65-73`). In Open mode the hook accepts every peer that completes the handshake (`:210`) and delegates access control to iroh-docs capabilities. The Strict variant's own documentation (`:13-18`) notes that a joiner's reverse sync is rejected there unless both sides are pre-populated — which is why Open is the default, and why revoking a peer in a deployment that runs Open cannot close the transport.

Revocation removes grants, so the peer's next sync is refused and blob fetches fail (AUTH-018). What survives is the QUIC connection and the peer's replica of the documents it already synced: an operator who revoked a peer sees it still connected, and nothing in the spec says whether that is a defect or the intended boundary.

## Design

Write the answer where the behaviour lives — `specs/authorization.md` § "Periodic Authorization Enforcement" — with a stable ID and a bound test, and make it name the mode: if revocation MUST close live connections, the enforcement sweep calls `disconnect_peer` for every revoked node ID and the test measures the close within a bound; if it MUST NOT, the spec states what Open mode is for and what a revoked peer retains (replica bytes already synced, no new fetches), so the residual access is documented rather than assumed.

Recommendation to check, not to skip: keep Open as the bootstrap mode, require Strict for deployments where revocation must be physical, and state that grant revocation is the enforcement boundary in Open. That preserves the default and removes the ambiguity for the operator.

## Acceptance Criteria

- [ ] `specs/authorization.md` states, with an invariant ID and a bound test, whether revoking a peer MUST close its live connections in Open mode.
- [ ] The statement names what a revoked peer retains in Open mode (its replica, no new blob fetches) or what is closed, with the timeout the test asserts.
- [ ] If "must close" is chosen: the enforcement sweep disconnects revoked node IDs and a test shows the connection closed within the stated bound.
- [ ] If "must not" is chosen: `AuthHook`'s connection registry is either used only by Strict mode or documented as such, and no dead code path implies enforcement that does not happen.
- [ ] `docs/10-deployment.md` repeats the answer in one line, since the operator is the one who chooses the mode.
