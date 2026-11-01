## 2026-10-31 — fix(tickets): revoke a fully-claimed ticket (Story 89)

- Scope: packages/backend/src/handlers/tickets.rs (revocation gate covers `Pending | Claimed`), packages/backend/tests/api_tickets.rs (claimed-revoke regression test; the 409 test now revokes through the API), specs/ticket-lifecycle.md (§ Ticket Revocation), requirements/[User-story-89]ticket-revoke-claimed-noop.md (State Defined -> Implemented, criteria ticked), requirements/README.md (regenerated), spdd/review/lightweight-waiver.md (this entry).
- Why lightweight: Root-cause bugfix closing user story 89 acceptance criteria — the handler gate excluded the claimed state and the cascade itself is unchanged; no new API surface, schema or policy.
- Risk check: TDD — the claimed-revoke test failed before the fix with the live signature (`claimed` returned instead of `revoked`) and passes after; the pending revoke path, the 409 re-share path, Story 87's re-issue window, Story 101's rejection and Story 105's constraint semantics stay green; full backend gate run locally.
- Follow-up: re-run the live repro on a deployed host with the next release, then close the card to Done.
