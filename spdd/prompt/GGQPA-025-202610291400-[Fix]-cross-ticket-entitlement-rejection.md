# GGQPA-025 — [Fix] Deterministic 403 for an entitlement from another space

<!-- prettier-ignore -->
Date: 2026-10-29
State: implemented
Story: [User Story 101](../../requirements/%5BUser-story-101%5Dcross-ticket-entitlement-rejection-deterministic.md)
Analysis: [GGQPA-025 analysis](../analysis/GGQPA-025-202610291400-%5BAnalysis%5D-cross-ticket-entitlement-rejection.md)

## R — Requirements

Redeeming an invite whose entitlement belongs to another space returns 403 on every lookup path.

## E — Entities

`SpaceInvite.space_id`, `StoredIssuedTicket.share_id`, entitlement `issued_ticket_id`.

## A — Approach

`validate_local_ticket(state, space_id, ticket_str, entitlement_id)` rejects a resolved record whose `share_id != space_id` with `AppError::forbidden("entitlement does not belong to this ticket")` before status/Cedar checks.

## S — Structure

- `packages/backend/src/handlers/join_pipeline.rs` — new parameter + check.
- `packages/backend/src/services/invite_service.rs` — pass `invite.space_id`.
- `specs/authorization.md` — AUTH-014.

## O — Operations

1. RED: integration test forcing the fallback path; unit test for the pipeline step.
2. GREEN: add the check; update existing call sites.
3. Gate: fmt, clippy `--tests -D warnings`, `pnpm test:backend` twice.

## N — Norms

No behavior change for invites of the same space; the fallback stays.

## S — Safeguards

The check precedes `ticket unavailable` so the outcome never depends on the other ticket's status.
