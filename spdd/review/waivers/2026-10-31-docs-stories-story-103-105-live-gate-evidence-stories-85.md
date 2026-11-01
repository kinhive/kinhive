## 2026-10-31 — docs(stories): Story 103/105 live-gate evidence, Stories 85/103/105 -> Done

- Scope: requirements/[User-story-103]owner-restart-stalls-live-sync-on-live-hosts.md (live-gate evidence, AC 1 ticked, State -> Done), requirements/[User-story-85]restart-stops-live-sync.md (live owner-restart row verified, State -> Done), requirements/[User-story-105]ticket-constraint-update-replaces-whole-set.md (live repro evidence, State -> Done), requirements/README.md (regenerated), spdd/review/lightweight-waiver.md (this entry).
- Why lightweight: Docs-only reconciliation of measured live evidence on the two-host deployment; no code, spec or script change.
- Risk check: Zero runtime impact. Evidence measured on the deployed build (master `9303380`, hot-patched): Story 103 gate 3/3 owner-restart cycles with adds within 30 s, down-window file and post-restart tombstone applied, joiner never restarted; Story 105 repro passed (constraint set replaced exactly, claim after the added 60 s limit denied, HTTP 403). No infrastructure identifiers in the cards (host-a/host-b only).
- Follow-up: none — Story 85, Story 103 and Story 105 are the closing cards for the Night 1 live-gate findings.
