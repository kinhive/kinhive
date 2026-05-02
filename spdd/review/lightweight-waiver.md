# Lightweight SPDD Waiver

Use this file only for commits that intentionally skip full SPDD.
Update the entry for each commit where you rely on lightweight flow.

## Entry Template

- Date: YYYY-MM-DD
- Scope: paths changed
- Why lightweight: root-cause bugfix/docs/tooling/hotfix reason
- Risk check: why full REASONS canvas is unnecessary
- Follow-up: any prompt sync or doc updates required later

---

## 2026-05-02 — Multi-session refactoring + SPDD tooling bootstrap

- Scope: packages/backend, packages/web, scripts/hooks, .husky, .github/copilot-instructions.md
- Why lightweight: five targeted bug fixes and two UI improvements with clear root cause; no new domain concepts. SPDD enforcement tooling itself bootstraps the process. Mount filter, ticket reuse, TicketsTab map, theme prefs, button labels, and hook scaffolding.
- Risk check: all changes are self-contained improvements with full test coverage (backend tests pass). No new external API contracts.
- Follow-up: once the first feature-level story is built post-bootstrap, use full SPDD flow.

## 2026-05-02 — Bidirectional sync refactoring and conflict resolution docs

- Scope: packages/backend/src/handlers/shares.rs, join_pipeline.rs, lib.rs, reconciler.rs; tests/e2e/test_backend_e2e.test.mts; todos/
- Why lightweight: three targeted refactors to existing bidirectional sync feature (already tested, no new user-facing behavior): (1) Extract `start_bidirectional_sync` helper to reduce duplication, (2) Document LWW conflict semantics and known limitations in reconciler module docs (preparation for future concurrent-write detection), (3) Test hardening with `pollUntil` for resilience against race conditions. No new capabilities or APIs.
- Risk check: Refactors are local (single module or file-level) with no cross-component behavior changes. E2E test passes (31/31 backend tests). Cargo fmt + clippy + cargo test all pass. Documentation addition has zero runtime impact.
- Follow-up: Watcher-origin tracking (Option A for reducing redundant downloads) deferred to separate refactor; documented in todos/watcher-origin-tracking.md.
