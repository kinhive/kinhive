# User Story 114: Revocation cascades to access a peer passed on

## Status

State: Defined
Readiness: Needs a per-edge revocation design — the current model has no record of which grant came from which peer, so there is nothing to walk. Measured on the Story 70 harness (PR #122).
Related: Story 70 (three-peer harness), Story 79 (write-capable re-share, design undecided), Story 88 (per-entitlement revocation does not tear down an established grant), Story 13, AUTH-016.

## Story

As a share owner revoking a peer, I want the access that peer passed on to disappear with it, so that revoking a branch of the tree stops it instead of only cutting the first edge.

## Problem

Revocation is local to the revoking node. When A revokes B, A removes B's grants and whitelist entry, but the grant C obtained through B is a second-generation record that A never saw: it survives the next authorization sweep and restarts of A, B and C. `specs/authorization.md` § "Re-Share Transitivity" records this as AUTH-016 with **Not met** — revocation is not transitive, and cascading it needs a per-edge design.

The observable consequence is a live access path the owner believes closed: C keeps syncing from B, and B — if it is still running — keeps serving it, because B was never told to drop C and A has no edge to invalidate.

## Design

Not decided; the shape is a provenance edge rather than a new sweep:

- Every grant records the grant it was derived from (the entitlement or invite it was minted from), so each peer holds a chain A → B → C.
- Revoking B on A emits a revocation that names B; B drops the grants it minted from its grants-carrying records and forwards the revocation to the peers it re-shared to. A peer that is offline at revocation time applies the pending revocation on the next sweep.
- A peer that refuses to forward is the residual risk: without a signature chain the upstream owner cannot prove the downstream grant's provenance. Decide explicitly whether that is acceptable (honest-but-buggy model) or whether grants need owner-signed provenance.

Story 79 (write-capable re-share) will mint grants along the same edges, so this design should be settled before that one — otherwise it lands twice.

## Acceptance Criteria

- [ ] Given A revokes B while C holds access obtained through B, when the next sweep runs on every peer, then C's access is refused by A and B and C cannot fetch from either. (today: `revoking_the_middle_peer_does_not_cascade_to_third_peer` pins the opposite — this scenario flips)
- [ ] The same holds after restarting A, B and C, and after a revoked peer was offline during the revocation.
- [ ] `AUTH-016` loses its **Not met:** clause and states the cascade contract; the bound test name is updated to match.
- [ ] The residual risk of a non-forwarding peer is stated in the spec, with the chosen trust model named.

## Spec

Spec: specs/authorization.md § "Re-Share Transitivity" (AUTH-016)

## Dependencies

- Story 79 — decides the edge model write-capable re-share uses; this story should follow it or land with it.
- Story 70 — the three-peer scenario that measures the current behaviour.
