# Lightweight Waiver Archive: 2025-07

Archived: 2026-05-15

---

## 2025-07-04 — Dependency safe updates (Phase 1) + frontend test fixes

- Scope: pnpm-lock.yaml, Cargo.lock, package.json, packages/web/src/client/components/**tests**/CommandPalette.test.mts, packages/web/src/client/components/**tests**/TicketsTab.test.mts, requirements/[User-story-2], docs/07-testing-strategy.md
- Why lightweight: Phase 1 safe patch/minor dependency updates within semver compatibility. Frontend test fixes are pre-existing breakages (label drift + missing prop), not new behavior changes.
- Risk check: All updates within semver ranges. Full build + backend tests (181 pass) + frontend unit tests (111 pass) + clippy clean. No API changes.
- Follow-up: vitest v4 (Phase 2), @types/node v25 (Phase 3), Tailwind syntax (Phase 4) tracked as separate decisions.
