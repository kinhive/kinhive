## 2026-10-31 — docs(stories): Story 13/87 live gate — expired-ticket re-share is claimable

- Scope: requirements/[User-story-13]ticket-re-sharing-with-entitlement-isolation.md (AC2 ticked, State Blocked -> Done), requirements/[User-story-87]reissued-entitlement-expiry-projection.md (State Implemented -> Done with the live evidence), requirements/README.md (regenerated), spdd/review/lightweight-waiver.md (this entry).
- Why lightweight: Docs-only reconciliation of measured live evidence on the two-host deployment; no code, spec or script change.
- Risk check: Zero runtime impact. Measured on the deployed build (master `9303380`, hot-patched 2026-10-31 01:07 on both hosts — one identical backend binary, sha256 `45603ea8…`, whose symbol table carries the `TicketWindow` type introduced by PR #107): 20/20 live probe checks passed, including the 403 `ticket unavailable` negative control on the original expired invite. No infrastructure identifiers in the cards (host-a/host-b only).
- Follow-up: none — Story 87 and Story 13 close out the expired-ticket re-share defect.
