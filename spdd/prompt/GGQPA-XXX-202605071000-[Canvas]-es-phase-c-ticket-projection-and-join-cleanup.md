# REASONS Canvas — ES Phase C Follow-on: Ticket Projection and Join Cleanup

| Field       | Value |
| ----------- | ----- |
| Canvas ID   | GGQPA-XXX-202605071000-[Canvas]-es-phase-c-ticket-projection-and-join-cleanup |
| Story       | `requirements/[User-story-12]full-event-sourcing-migration.md` |
| Status      | In progress |
| Norms       | `spdd/template/backend-norms.md` |
| Safeguards  | `spdd/template/global-safeguards.md` |

---

## R — Requirement

Continue the backend event-sourcing migration by moving join/ticket/protocol reads onto projection-backed event streams, removing dead legacy ticket-store CRUD methods, and keeping the relevant tests aligned with the event log.

## A — Approach

- Use `projection_cache.rs` for issued-ticket reads and Cedar policy recomputation.
- Keep local join validation and consumer binding event-backed instead of mutating legacy ticket tables.
- Remove unused ticket-store CRUD methods once no production path depends on them.
- Update tests to seed state through emitted ticket events where possible.

## Status

Implemented for the current slice:
- ticket projection reads now back join/ticket/protocol lookups
- local ticket consumption emits events only
- dead ticket-store CRUD methods removed from production code
- dependent tests rewritten to use projection-backed state
