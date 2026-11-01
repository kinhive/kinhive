## 2026-10-22 — Story 23 artifact reconciliation (review decisions)

- Scope: spdd/analysis/GGQPA-023-202610221321-[Analysis]-event-stream-compaction.md, requirements/[User-story-23]event-stream-compaction-and-cleanup.md, packages/backend/README.md
- Why lightweight: Docs-only — marks the analysis's Open Questions as resolved (answers given in the review thread) and reconciles the story's "Activity Log Preservation" references with the drop decision, plus checks off the Phase 1/2/4 acceptance criteria that shipped and documents the compaction env vars in the backend README.
- Risk check: No code changes. The story's activity-log references (Design, What Must Be Preserved, acceptance criteria, DELETE query, risk table, dependencies) are updated to reflect the in-memory activity log (no `event_id`). Phase 3 marked deferred.
- Follow-up: None. Phase 3 (non-terminal snapshot-fold) remains deferred.
