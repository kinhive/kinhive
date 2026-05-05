# Requirements Backlog

Status dashboard for all user stories. Updated manually — run `grep -A3 '## Status' requirements/[User-story-*` to regenerate.

## Status Legend

| Badge | Meaning                                        |
| ----- | ---------------------------------------------- |
| ✅    | **Done** — all phases implemented              |
| 🔶    | **Partial** — some phases done, more remaining |
| 📋    | **Proposed** — ready to start                  |
| 🚫    | **Blocked** — waiting on dependency            |
| ⏸️    | **Deferred** — intentionally postponed         |

## Story Index

| #   | Story                                          | Status | Notes                                   |
| --- | ---------------------------------------------- | ------ | --------------------------------------- |
| 1   | Backend Memory Budgets and Regression Guards   | 🔶     | Phase 1+2 done, Phase 3 deferred        |
| 2   | Dependency Upgrade Program and Verification    | 🔶     | Phase 1 done, Phases 2–4 pending        |
| 3   | Shared Folder UI Flow Redesign (Phase 2 and 3) | 📋     | Ready to start                          |
| 4   | Component Preview Environment for TSRX         | ⏸️     | Decision gate — not ready               |
| 5   | Watcher-Origin Tracking for Bidirectional Sync | ✅     | All phases implemented                  |
| 6   | Continuous Authorization Enforcement           | 📋     | Ready to start — security priority      |
| 7   | Per-Space Author Identity                      | 🔶     | Phase 1 done, backwards compat removed  |
| 8   | Living Specification Documents                 | ✅     | Spec framework established, audit added |
| 9   | Smart Entitlement Expiry Enforcement           | 🚫     | Blocked on ES Phase A.3                 |
| 10  | Improve Polling Fallback for File Watchers     | 📋     | Ready to start — revised: polling kept  |
| 11  | Gate Sync Behind Watcher Initial Scan          | 📋     | Ready to start                          |
| 12  | Full Event-Sourcing Migration                  | 📋     | 4 phases (A→D), Phase A ready           |

## Recommended Priority Order

1. **Story 12 Phase A** — close event emission gaps (unblocks Story 9)
2. **Story 6** — continuous authorization (security)
3. **Story 12 Phases B–C** — projection caches + mutation removal
4. **Story 10** — polling fallback improvements
5. **Story 11** — gate sync behind watcher scan
6. **Story 3** — UI flow redesign
7. **Story 12 Phase D** — drop legacy tables
8. **Story 2 Phases 2–4** — remaining dependency upgrades
