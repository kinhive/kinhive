# Analysis — Remove Ticket Payload Compatibility

| Field  | Value                                                                                     |
| ------ | ----------------------------------------------------------------------------------------- |
| ID     | GGQPA-XXX-202605082321-[Analysis]-remove-ticket-payload-compatibility                     |
| Story  | `spdd/archive/User-story-12/requirements/[User-story-12]full-event-sourcing-migration.md` |
| Status | Implemented                                                                               |
| Author | Sisyphus                                                                                  |

---

## Decision

Remove old ticket event payload compatibility now that the event-sourcing migration is complete and no persisted production event log exists.

## Rationale

`TicketEvent::Issued` had serde defaults for fields that are required by the current event schema. Those defaults allowed incomplete historical payloads to project successfully, which kept obsolete event shapes alive in tests and implementation.

## Scope

- Require current `TicketEvent::Issued` payload fields during deserialization.
- Delete the old-payload projection compatibility test.
- Keep projection tests for the current event-backed ticket shape.

## Risk Check

No backward compatibility is required for development-only data. Projection and ticket-store test suites cover the current event schema.
