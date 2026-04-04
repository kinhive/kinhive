# Migrate to notify Crate for OS-Native Filesystem Watching

## Context
- Current watcher behavior relies on polling scans with `walkdir::WalkDir` on a fixed interval.
- Goals: reduce detection latency, remove idle scan overhead, and improve scalability for larger trees.
- Existing sync-facing API shape should remain stable while implementation moves to OS-native events.

## Phase 1: Setup
- [ ] Add `notify = "6.1"` under backend dependencies.
- [ ] Add `packages/backend/src/fs/notify_adapter.rs`.
- [ ] Implement `NotifyFileWatcher` around `notify::Watcher`.
- [ ] Add backpressure/debouncing to coalesce rapid write bursts.

## Phase 2: Integration
- [ ] Update watcher integration in `packages/backend/src/fs/watcher.rs`.
- [ ] Replace polling loop with recursive `notify::Watcher::watch()` subscriptions.
- [ ] Feed normalized change events into existing iroh docs sync flow.
- [ ] Keep `WatcherManager` public API backward-compatible.

## Phase 3: Testing
- [ ] Add unit tests for debounce/coalescing behavior.
- [ ] Add integration test covering create/modify/delete detection within 500ms target.
- [ ] Verify no user-visible behavior regression relative to prior polling path.

## Decisions and Constraints
- Debounce target: 500ms.
- Recursive watch on share root.
- On watcher setup failure, fall back to polling for graceful degradation.
- Work depends on backend modularization boundaries (`sync/` and `fs/`) remaining intact.

## References
- https://docs.rs/notify/
- https://github.com/notify-rs/notify/blob/main/examples/debounce.rs

## Acceptance Criteria
- [ ] Filesystem changes are detected by event stream without full-tree periodic scans.
- [ ] Idle CPU usage is reduced compared to polling baseline.
- [ ] Tests verify coalescing behavior and detection latency expectations.
- [ ] Public `WatcherManager` interface remains compatible.
