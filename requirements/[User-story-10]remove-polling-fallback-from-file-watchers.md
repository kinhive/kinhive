# User Story 10: Remove Polling Fallback from File Watchers

## Status

- State: Proposed
- Readiness: Ready to start
- Priority: High (resource concern)

## Story

As a backend maintainer,
I want to remove the polling fallback from the file watcher,
so that the application does not silently degrade to a resource-intensive polling loop on filesystems that don't support OS-native watching.

## Problem

The current watcher has two paths:

1. **Notify path** (preferred): Uses OS-native filesystem events via the `notify` crate. Efficient, event-driven, low CPU/IO.
2. **Polling path** (fallback): When notify initialization fails, falls back to periodic `incremental_scan` with adaptive backoff (2s–configurable max). Walks the entire directory tree on each poll cycle.

Polling is too costly:

- Full directory tree walk on every cycle consumes IO and CPU proportional to file count.
- Even with adaptive backoff and directory mtime caching, the base cost is O(dirs) per cycle.
- `nice` level adjustment on Linux is a band-aid, not a fix.
- On constrained machines (target use case), polling for even one Space can dominate resource usage.
- Silent fallback means users don't know their watcher is in degraded mode.

## Proposed Behavior

1. **Remove the polling path entirely** from `start_watcher`.
2. If `notify` initialization fails, **return an error** instead of falling back.
3. The error should propagate to the API layer so the user sees a clear message: the filesystem does not support real-time watching.
4. Shares on unsupported filesystems can still be created and synced manually, but won't have automatic file detection.
5. Remove `WatcherRuntimeConfig` fields related to polling: `force_polling`, `poll_min_interval`, `poll_max_interval`, `poll_backoff_factor`, `linux_nice_level`.
6. Remove `WATCHER_FORCE_POLLING` environment variable.

## Acceptance Criteria

- [ ] Polling path removed from `start_watcher`.
- [ ] `force_polling` config and env var removed.
- [ ] Polling-related config fields removed from `WatcherRuntimeConfig`.
- [ ] `start_watcher` returns `Err` when notify fails (no silent fallback).
- [ ] Error message clearly indicates the filesystem doesn't support watching.
- [ ] `incremental_scan` function removed or marked as dead code (if needed for other purposes).
- [ ] `dir_cache` and adaptive backoff logic removed.
- [ ] `set_low_priority_for_polling` helper removed.
- [ ] Existing notify-path tests continue to pass.
- [ ] `specs/watcher-behavior.md` § OS-Native Watching with Polling Fallback updated to reflect removal.

## Out of Scope

- Adding alternative watching mechanisms (e.g., inotify direct, fanotify).
- Manual sync trigger API (future story if needed).

## Related Artifacts

- `packages/backend/src/fs/watcher.rs` — polling path (lines 441–479)
- `packages/backend/src/fs/watcher_config.rs` — `WatcherRuntimeConfig`
- `specs/watcher-behavior.md` § OS-Native Watching with Polling Fallback
