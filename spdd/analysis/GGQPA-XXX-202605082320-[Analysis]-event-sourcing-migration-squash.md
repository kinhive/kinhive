# Analysis — Event-Sourcing Migration Squash

| Field  | Value                                                                                     |
| ------ | ----------------------------------------------------------------------------------------- |
| ID     | GGQPA-XXX-202605082320-[Analysis]-event-sourcing-migration-squash                         |
| Story  | `spdd/archive/User-story-12/requirements/[User-story-12]full-event-sourcing-migration.md` |
| Status | Implemented                                                                               |
| Author | Sisyphus                                                                                  |

---

## Decision

Squash the backend SQLite migration set into one development-time init migration that creates only the current event-sourced schema.

## Rationale

The app is still in development and has no production databases to migrate. Keeping upgrade/drop migrations for pre-event-sourcing tables adds maintenance cost and causes tests/docs to preserve obsolete concepts. A single init migration better reflects the current runtime contract.

## Scope

- Keep the migration loader and `schema_migrations` tracking.
- Replace the split migration sequence with `0000_init.sql`.
- Create only current runtime tables: `schema_migrations`, `joined_tickets`, `events`, `snapshots`, `ticket_state_cache`, and `peer_state_cache`.
- Update migration tests to verify discovered migrations are tracked by version/name without depending on a fixed migration count.

## Risk Check

No production migration compatibility is required. Current-schema creation and backend tests verify fresh databases still initialize correctly.
