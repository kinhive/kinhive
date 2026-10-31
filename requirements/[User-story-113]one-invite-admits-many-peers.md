# User Story 113: One invite admits more than one peer

## Status

State: Defined
Readiness: Blocked on a product decision — single-claim is a deliberate-looking default, and widening it touches metadata isolation (Story 13). Measured on the Story 70 harness (PR #122).
Related: Story 13 (ticket re-sharing with entitlement isolation), Story 32 (invite model), Story 97 (peer groups as grant targets), AUTH-014.

## Story

As a share owner inviting a group, I want one invite link to admit more than one peer, so that adding a second or third member does not need a hand-issued ticket per peer.

## Problem

An entitlement is single-claim: `max_uses` defaults to one, and redeeming an already-claimed invite answers 403 `ticket already claimed`. Every additional peer therefore needs its own ticket. In the three-peer swarm scenario the third peer must join the same share twice — once per provider — to hold two grants, because one grant cannot cover both joins.

This also caps any future group workflow: Story 97 (peer groups as grant targets) would grant to a group but not let the group's members claim through a single link, and an owner who wants three peers on one space issues three tickets.

The counterweight is Story 13's isolation property: a ticket must not leak existing peers' node ids, addresses or claim history to a new claimant. A multi-claim link keeps that property only if each claim is bound independently and nothing about prior claims is exposed.

## Design

Two directions; the owner picks one.

1. **Expose the claim bound.** Add `max_uses` to invite creation (default stays 1), with each claim still bound to the claiming node id as a fresh entitlement, and the existing isolation rules unchanged. A third peer then redeems one link once per provider only because it wants two grants, not because the ticket forbids a second claimant.
2. **Keep single-claim and say so.** Document single-claim as a product property in the invite spec and the UI copy, and re-scope Story 97 so groups fan out into one ticket per member. No code change to the claim path.

## Acceptance Criteria

- [ ] The chosen direction is stated in the invite/ticket spec with a statement ID, and the UI copy matches it.
- [ ] If multi-claim lands: two peers redeem the same invite and both hold independent grants, neither learns the other's node id, address or claim time, and exhausting `max_uses` returns the same 403 as today.
- [ ] If single-claim stays: the swarm scenario's double join is documented as the product constraint it is, not as a test workaround.
- [ ] A three-peer scenario covers whichever contract is chosen (`packages/backend/tests/three_peer_swarm.rs`).

## Spec

Spec: specs/authorization.md § "Entitlement Security Properties" (AUTH-014)

## Dependencies

- Story 13 — isolation properties that must survive a multi-claim link.
- Owner decision on the direction above.
