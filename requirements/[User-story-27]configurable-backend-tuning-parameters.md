# User Story 27: Configurable Backend Tuning Parameters

## Status

- State: Proposed
- Readiness: Ready — audit complete, implementation pattern established
- Priority: Medium (operational flexibility)
- Depends on: None

## Story

As a backend operator,
I want key timing, sizing, and threshold parameters to be configurable via environment variables,
so that I can tune the application for different network conditions, hardware profiles, and dataset sizes without rebuilding.

## Problem

The backend has ~9 operationally-relevant hardcoded values scattered across modules. The watcher subsystem already demonstrates the right pattern (11 env vars via `WatcherConfig`), but sync timing, authorization enforcement, share joining, and store tuning lack equivalent configurability.

## Naming Convention

All env vars follow the pattern `kinhive_{MODULE}_{PARAMETER}`:

| Prefix | Module |
| --- | --- |
| `kinhive_SYNC_` | Sync loop, progress reporting |
| `kinhive_AUTH_` | Authorization enforcement |
| `kinhive_SHARE_` | Share joining, manifest fetching |
| `kinhive_STORE_` | Event store, activity log, projection cache |
| `kinhive_MIRROR_` | Mirror cursor, batch sizing |

Existing `WATCHER_*` vars predate this convention and remain unchanged for backward compatibility.

## Parameters

### Sync Timing (`kinhive_SYNC_`)

| Env Var | Default | Unit | File | Description |
| --- | --- | --- | --- | --- |
| `kinhive_SYNC_LOOP_INTERVAL_SECS` | `3` | seconds | `sync/progress.rs` | Main sync loop polling interval |
| `kinhive_SYNC_PROGRESS_THROTTLE_MS` | `750` | milliseconds | `sync/progress.rs` | Min interval between progress SSE updates |

### Authorization (`kinhive_AUTH_`)

| Env Var | Default | Unit | File | Description |
| --- | --- | --- | --- | --- |
| `kinhive_AUTH_ENFORCEMENT_INTERVAL_SECS` | `10` | seconds | `lib.rs` | Periodic entitlement expiry check interval |

### Share Joining (`kinhive_SHARE_`)

| Env Var | Default | Unit | File | Description |
| --- | --- | --- | --- | --- |
| `kinhive_SHARE_IMPORT_TIMEOUT_SECS` | `10` | seconds | `lib.rs` | Timeout for iroh-docs document import |
| `kinhive_SHARE_MANIFEST_TIMEOUT_SECS` | `2` | seconds | `services/share_service.rs` | Timeout per manifest fetch attempt |
| `kinhive_SHARE_MANIFEST_MAX_ATTEMPTS` | `50` | count | `services/share_service.rs` | Max manifest fetch retry attempts |

### Store Tuning (`kinhive_STORE_`)

| Env Var | Default | Unit | File | Description |
| --- | --- | --- | --- | --- |
| `kinhive_STORE_MAX_ACTIVITY_EVENTS` | `200` | count | `store/activity.rs` | Max in-memory activity events |
| `kinhive_STORE_SNAPSHOT_THRESHOLD` | `100` | count | `store/projection_cache.rs` | Events before projection snapshot |

### Mirror (`kinhive_MIRROR_`)

| Env Var | Default | Unit | File | Description |
| --- | --- | --- | --- | --- |
| `kinhive_MIRROR_CURSOR_BATCH_SIZE` | `2048` | count | `services/share_service.rs` | Mirror cursor page size |

## Implementation Pattern

Follow the established `WatcherConfig` pattern:

```rust
fn env_or<T: FromStr>(var: &str, default: T) -> T {
    std::env::var(var)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}
```

Options:
1. **Per-module config structs** (like `WatcherConfig`) — each module reads its own vars at init.
2. **Central `AppConfig`** — single struct read at startup, threaded through `AppState`.

Recommendation: Option 2 (central `AppConfig`) for consistency, but keeping `WatcherConfig` separate since it's already established.

## Acceptance Criteria

- [ ] All 9 parameters readable from environment variables
- [ ] Defaults match current hardcoded values (no behavioral change on upgrade)
- [ ] Invalid values fall back to defaults (parse errors are non-fatal)
- [ ] Startup log prints effective configuration for each parameter
- [ ] Existing `WATCHER_*` env vars continue to work unchanged
- [ ] Documentation lists all available env vars with defaults

## Scope Out

- Renaming existing `WATCHER_*` env vars (backward compat)
- Hot-reloading env vars at runtime (restart required)
- Config file support (env vars only for now)
- UI for configuration management
