# User Story 98: Per-peer accessible content catalog (what can I fetch from you)

## Status

State: Draft
Readiness: Outline only — protocol placement (new ALPN vs extension of the entitlement-claim exchange) and the operator-facing variant are open; needs owner prioritization.
Origin: Proposed 2026-10-29 from a cross-project comparison (Chorrent, ringdrop) against Kinhive; Draft — awaiting owner prioritization.

## Story

As a peer that has been granted access to a Space,
I want to ask another node which content I can currently fetch from it,
so that I can preview what an invite will give me, see which providers are live, and so that transitivity questions can be tested directly.

## Problem

- There is no protocol surface that lets a **remote** peer ask "what can I fetch from you right
  now". `GET /api/contentProviders` exists, but it is a local operator API behind the admin
  bearer token.
- `/kinhive/content-announce/1` is push-only and fire-and-forget: a peer learns about
  content only if someone announces it while connected.
- Consequences:
  - The UI cannot preview what an invite will yield before or right after joining.
  - Churn handling cannot see provider liveness per hash.
  - Story 70's transitivity questions (for example "Can a read-only joiner act as a content
    provider for a third peer?") have no surface to be answered or tested on.

Origin idea: ringdrop's catalog ALPN `/ringdrop/catalog/0` — a peer can list which blobs are
accessible **to it** on a remote node, gated by an explicit `blob-list` grant.

## Approach (outline)

1. **A catalog surface**, either:
   - a new ALPN next to `/kinhive/content-announce/1`, or
   - an extension of the existing `/kinhive/entitlement-claim/1` exchange.
2. **Per-requester view.** The answer is the intersection of the Space's content with the
   requester's entitlements and the blob-level authorization rules (`specs/authorization.md`
   § Blob-Level Authorization, AUTH-006..AUTH-010). Optionally, provider availability per hash.
3. **Deny before payload.** Authorization is evaluated before any catalog bytes are sent
   (ringdrop's gate semantics; matches deny-by-default in Kinhive).
4. **No metadata leak.** The response never contains anything outside the requester's own view.
5. **Auditable.** Catalog requests and denials are recorded like other authorization decisions.

```mermaid
sequenceDiagram
    participant Peer as Requesting peer
    participant Node as Serving node
    participant Auth as Entitlements and blob authorization
    Peer->>Node: open catalog connection for a Space
    Node->>Auth: check requester entitlement and grant
    alt not authorized
        Auth-->>Node: deny
        Node-->>Peer: denied, no payload sent
    else authorized
        Auth-->>Node: allow with requester scope
        Node->>Node: intersect Space content with requester scope
        Node-->>Peer: catalog of hashes visible to this requester
    end
    Node->>Node: record audit event
```

## Acceptance Criteria

- [ ] Given a peer with a valid entitlement for Space S, When it requests the catalog, Then it receives exactly the hashes it is authorized to fetch — no more, no fewer.
- [ ] Given an expired or revoked entitlement, When the peer requests the catalog, Then it receives an empty or denied answer.
- [ ] Given a peer with no entitlement, When it opens a catalog request, Then it is denied before any catalog payload is sent.
- [ ] Given two peers with different views of the same node, When each requests the catalog, Then a leak test proves neither ever sees entries visible only to the other.
- [ ] Catalog requests and denials are auditable.
- [ ] The catalog behavior is specified with normative IDs in `specs/authorization.md` and bound to tests.

## Dependencies

- Entitlement and ticket lifecycle (shipped) — `specs/ticket-lifecycle.md`, `specs/authorization.md`.
- Blob authorization tests for SEC-004/005/006 (`packages/backend/tests/blob_auth_security.rs`, `claim_security.rs`).
- Story 70 (three-peer scenario tests — Defined) — harness to test catalog answers across three peers.
- `/kinhive/content-announce/1` (shipped) — sibling protocol.

## Risks

| Risk                                                                              | Mitigation                                                                                                          |
| --------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------- |
| The catalog itself leaks Space structure or hashes                                | Requester-scoped intersection only; dedicated leak test.                                                            |
| Divergence between the catalog answer and what blob authorization actually allows | Compute both from the same authorization path; a test asserts every catalog entry is fetchable and nothing else is. |
| Catalog used for enumeration or load                                              | Same deny-by-default gate and payload bounds as content-announce; rate limiting is an open question.                |

## Open Questions

1. **Placement.** New ALPN, or an extension of `/kinhive/entitlement-claim/1`?
2. **Operator-facing variant.** Should the same per-peer view also be available at the HTTP API
   level (for example "what can peer X fetch from me"), next to `GET /api/contentProviders`?
3. **Provider availability.** Should the catalog list other providers per hash, and if so, how is
   that kept from leaking which other peers hold the Space?
4. **Explicit permission.** Is the catalog implied by read access, or does it need its own grant
   (like ringdrop's `blob-list`)?
5. **Size limits and pagination** for large Spaces.

## References

- `packages/backend/src/protocol/content_announce.rs` — `/kinhive/content-announce/1`
- `packages/backend/src/protocol/entitlement_claim.rs` — `/kinhive/entitlement-claim/1`
- `packages/backend/src/store/content_provider_registry.rs`
- `specs/authorization.md` § Blob-Level Authorization (AUTH-006..AUTH-010)
- `specs/sync-reconciliation.md` § Content Provider Registry
- `requirements/[User-story-70]three-peer-scenario-tests.md`
- ringdrop — catalog ALPN `/ringdrop/catalog/0` with a `blob-list` grant (origin idea)
