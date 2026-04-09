# Watcher Enhancements Phase 2

## Context
- Harden filesystem watching (OS-native + polling fallback) for production behavior.
- Reflect real implementation progress with verifiable checklists.
- Keep this file only while follow-up items remain.

## Phase 1: Core Hardening (Completed)
- [x] Debounce supports time-window flush and max-pending threshold flush.
- [x] Rename/move coalescing is implemented (`Moved` with `moved_from`).
- [x] Linux polling niceness lowering is implemented (best-effort).
- [x] Polling uses backoff and avoids overlapping scans.
- [x] Per-directory cache limits are enforced with truncation tracking.
- [x] Phase-2 metadata checks run with bounded parallelism.
- [x] Watcher runtime config extracted to `watcher_config.rs` with env overrides.
- [x] Watcher logging macros are in place for consistent prefixes.
- [x] Strict clippy pass is clean (`cargo clippy -p backend-rs -- -D warnings`).
- [x] Watcher behavior docs and test guidance were updated in repository docs.

## Phase 2: Refactor Follow-Ups (Completed)
- [x] Debounce coalescing extracted to testable `DebounceState` with unit tests.
- [x] Deterministic debounce flushing hook added (`flush_ready_at`) for deadline tests.
- [x] Truncated cache entries clear `direct_files` payload (`direct_files_bytes = 0`).
- [x] Focused cache-limit tests added:
- [x] `cache_limit_truncation_clears_direct_files_payload`
- [x] `cache_limit_not_reached_keeps_direct_files_payload`
- [x] `WatcherRuntimeConfig` defaults/clamping tests added.

## Phase 3: Remaining Follow-Ups
- [ ] Add a polling-path integration test proving no false removals across repeated scans of a very wide directory.
- [ ] Add structured watcher diagnostics fields (`event_count`, `debounce_flush_reason`, `scan_duration_ms`).
- [ ] Decide whether watcher config remains env-based or moves to a config file (`watcher.toml`) in a future phase.

## Acceptance Criteria
- [x] User-visible/API watcher behavior remains correct under rename, modify, delete, and fallback polling scenarios.
- [x] Tests were added/updated for debounce coalescing, cache truncation behavior, and runtime config parsing.
- [x] Relevant docs were updated (root README guidance and watcher comments).
- [ ] Phase 3 follow-up items are completed, then this todo file is deleted per `todos/README.md`.
