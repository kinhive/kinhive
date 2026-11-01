# User Story 115: A remote claim enforces the ticket-level Cedar policy

## Status

State: Defined
Readiness: Ready to take — the local join path already evaluates the issued ticket's policy (`packages/backend/src/handlers/join_pipeline.rs:113`), so the remote ALPN can call the same engine. The only decision is the absent-policy case, and it belongs in the spec, not in a variant menu.
Related: Story 6 (re-evaluation after join, not at claim), Story 13 (re-issue), Story 101 (cross-ticket rejection), AUTH-003, `spdd/analysis/burndown-audit-2026-10-31/[Analysis]-cedar-authhook-security-review.md`.

## Story

As a share owner, I want a remote claim to be denied whenever a local join with the same ticket would be denied, so that the two ways into a share cannot disagree about what a ticket allows.

## Problem

A ticket carries two policies: one on the issued ticket (`ticket_store` record `cedar_policy`) and one per entitlement. The local join path evaluates both — the ticket policy first (`join_pipeline.rs:113`), with the consumer count read from the projection (`:117`), then the entitlement policy (`:183`). The remote claim path evaluates only the entitlement policy (`packages/backend/src/protocol/entitlement_claim.rs:232`) and never reads the issued ticket's policy; the comment above it (`:229-231`) claims the two paths are equivalent.

What that lets through:

- A ticket with `max_uses = 1`, consumed by a local join, can still be claimed remotely on a fresh entitlement minted from it — the remote path never asks how many consumers the ticket already has.
- Constraints tightened after issue reach a local join and not a remote claim, so the same ticket means two different things depending on which entry point the guest uses.
- Both paths are `if let Some(...)` with no `else`, so an absent policy fails open on both. The local path is at least consistent about it; the remote path is consistent by accident.

## Design

Evaluate the issued ticket's policy in the remote claim path before binding, using the same `TicketPolicyEngine` and the same inputs the local path uses (`projected_consumer_count`, not the stale `use_count` on the record). Read the policy and the consumer count under the existing per-ticket claim lock so the count cannot change between evaluation and binding.

Record the absent-policy rule once, in `specs/authorization.md` § "Entitlement Claim Flow" under AUTH-003: either a ticket with no policy denies (fail closed, matching the blob-auth rule in AUTH-009) or its absence is documented as "no constraints". Whichever is picked applies to both paths in the same change — a divergence here is the defect this card exists for.

## Acceptance Criteria

- [ ] Given a ticket with `max_uses = 1` consumed by a local join, When a different node makes a remote claim on a fresh entitlement of it, Then the claim is denied by policy.
- [ ] Given the ticket's constraints are tightened after issue, When a remote claim arrives, Then it follows the new constraints, judged against the projected consumer count.
- [ ] A ticket whose policy is `None` behaves identically on both paths, and the chosen rule is stated in `specs/authorization.md` (AUTH-003) with a bound test.
- [ ] A re-claim by the already-bound node stays idempotent and does not consume use-count (`claim_security.rs` stays green).
- [ ] The comment at `entitlement_claim.rs:229-231` describes what the code does after this change.

## Spec

Spec: specs/authorization.md § "Entitlement Claim Flow" (AUTH-003)

## Dependencies

- None for implementation; the spec wording is the only coordination point with Story 6's re-evaluation rule.
