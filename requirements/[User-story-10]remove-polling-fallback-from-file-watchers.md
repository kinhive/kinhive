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

## Filesystem Watcher Compatibility Research

The `notify` crate uses OS-native APIs: **inotify** (Linux), **FSEvents** (macOS), **ReadDirectoryChangesW** (Windows), **kqueue** (BSD/iOS). These are kernel-level mechanisms that only work on locally-mounted filesystems whose kernel drivers emit change events.

### Cases Where OS Watchers Fail

| Scenario                                 | Platform    | Probability         | Impact                                                                             |
| ---------------------------------------- | ----------- | ------------------- | ---------------------------------------------------------------------------------- |
| **NFS mounts**                           | All         | High for NAS setups | inotify/FSEvents not triggered — changes made by remote hosts are invisible        |
| **SMB/CIFS mounts**                      | Linux       | Medium              | Similar to NFS; changes from other clients not visible                             |
| **SSHFS / FUSE-based mounts**            | Linux       | Medium              | FUSE may or may not relay inotify events; depends on implementation                |
| **Docker bind-mounts (macOS M1)**        | macOS       | Low-Medium          | `Function not implemented (os error 38)` — FSEvents not available inside emulation |
| **WSL watching Windows paths**           | Windows/WSL | Medium              | Cross-filesystem boundary; events not emitted (notify issue #254)                  |
| **Pseudo-filesystems (`/proc`, `/sys`)** | Linux       | N/A (not relevant)  | No change events; but users won't share `/proc`                                    |
| **inotify watch limit exhaustion**       | Linux       | Low (configurable)  | `No space left on device` — too many files/dirs; fixable with sysctl               |
| **Very large directories (>100k files)** | Linux       | Low                 | inotify may drop events under pressure                                             |

### Key Insight: Local-Only Changes Are Always Detected

The critical distinction is **who makes the change**:

- **Local process writes to local filesystem** → inotify/FSEvents always fires ✓
- **Remote host writes to NFS/SMB mount** → inotify does NOT fire ✗
- **Local process writes to NFS mount** → inotify fires for the local process's changes ✓

Since our watcher monitors a **locally-owned directory** where the local application is the one writing files, the primary use case (user edits files on their own machine) is reliably covered on all major platforms. The NFS/SMB gap only matters if a user mounts a network share as their Space root AND expects changes made by other machines to be detected — an edge case for our P2P app.

### Probability Assessment

For our target users (personal devices syncing local folders):

- **>95% of users**: Local SSD/HDD → OS watchers work perfectly
- **~3-4%**: Docker/container setups → may need manual sync trigger
- **~1-2%**: Network-mounted storage as Space root → watchers won't detect remote changes

### Recommendation

Removing the polling fallback is safe. For the edge cases, a clear error message and a future "manual sync trigger" API (out of scope for this story) provide a better UX than silently burning CPU on polling.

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
