# REASONS Canvas — ES Phase C Follow-on: Ticket Projection and Join Cleanup

| Field      | Value                                                                                     |
| ---------- | ----------------------------------------------------------------------------------------- |
| Canvas ID  | GGQPA-XXX-202605071000-[Canvas]-es-phase-c-ticket-projection-and-join-cleanup             |
| Story      | `spdd/archive/User-story-12/requirements/[User-story-12]full-event-sourcing-migration.md` |
| Status     | Completed                                                                                 |
| Norms      | `spdd/template/backend-norms.md`                                                          |
| Safeguards | `spdd/template/global-safeguards.md`                                                      |

---

## R — Requirement

Continue the backend event-sourcing migration by moving join/ticket/protocol reads onto projection-backed event streams, removing dead legacy ticket-store CRUD methods, and keeping the relevant tests aligned with the event log.

## A — Approach

- Use strict event emission so append failures surface immediately and refresh projection caches synchronously.
- Materialize entitlements, consumer bindings, and peer grants from the event log instead of legacy table reads.
- Keep legacy mutable store methods in place for tests/migrations; defer physical removal to Phase D.
- Add focused projection and API coverage for issue/revoke/join event-only behavior.

## Status

Implemented for the current slice:

- strict event emission now backs Phase C production writes and refreshes projections synchronously
- ticket, entitlement, consumer-binding, and peer-grant reads now come from projection/event helpers
- issue/revoke/join/protocol/peer revocation flows no longer mutate legacy ticket/access tables directly
- tests and story docs now cover the Phase C projection-backed behavior while leaving legacy store methods for Phase D
