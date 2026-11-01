## 2026-10-22 — Event compaction retention boundary (off-by-one-ms)

- Scope: packages/backend/src/store/event_store.rs
- Why lightweight: Bugfix with a clear root cause. `compact_terminal_streams` filtered with `created_at < cutoff`; when `retention_days=0` the cutoff is `now` at millisecond precision, so events appended in the same millisecond were never eligible and the first compaction deleted 0 instead of the expected 3 (`compaction_is_idempotent` failed deterministically in CI). One-character fix (`<` → `<=`).
- Risk check: The inclusive boundary only widens deletion to events exactly at the cutoff — for any positive retention the difference is sub-millisecond and irrelevant (`retention_window_preserves_recent_events` still deletes 0 at 1000 days). All 3 `event_compaction` integration tests pass locally.
- Follow-up: None.
