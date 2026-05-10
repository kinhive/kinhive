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

All env vars follow the pattern `{MODULE}_{PARAMETER}`, grouped by subsystem:

| Prefix     | Module                                      |
| ---------- | ------------------------------------------- |
| `SYNC_`    | Sync loop, progress reporting               |
| `AUTH_`    | Authorization enforcement                   |
| `SHARE_`   | Share joining, manifest fetching            |
| `STORE_`   | Event store, activity log, projection cache |
| `MIRROR_`  | Mirror cursor, batch sizing                 |
| `WATCHER_` | File watcher (already exists)               |

Existing `WATCHER_*` vars are renamed to follow the same convention.

## Parameters

### Sync Timing (`SYNC_`)

| Env Var                       | Default | Unit         | File               | Description                               |
| ----------------------------- | ------- | ------------ | ------------------ | ----------------------------------------- |
| `SYNC_LOOP_INTERVAL_SECS`    | `3`     | seconds      | `sync/progress.rs` | Main sync loop polling interval           |
| `SYNC_PROGRESS_THROTTLE_MS`  | `750`   | milliseconds | `sync/progress.rs` | Min interval between progress SSE updates |

### Authorization (`AUTH_`)

| Env Var                            | Default | Unit    | File     | Description                                |
| ---------------------------------- | ------- | ------- | -------- | ------------------------------------------ |
| `AUTH_ENFORCEMENT_INTERVAL_SECS`   | `10`    | seconds | `lib.rs` | Periodic entitlement expiry check interval |

### Share Joining (`SHARE_`)

| Env Var                         | Default | Unit    | File                        | Description                           |
| ------------------------------- | ------- | ------- | --------------------------- | ------------------------------------- |
| `SHARE_IMPORT_TIMEOUT_SECS`    | `10`    | seconds | `lib.rs`                    | Timeout for iroh-docs document import |
| `SHARE_MANIFEST_TIMEOUT_SECS`  | `2`     | seconds | `services/share_service.rs` | Timeout per manifest fetch attempt    |
| `SHARE_MANIFEST_MAX_ATTEMPTS`  | `50`    | count   | `services/share_service.rs` | Max manifest fetch retry attempts     |

### Store Tuning (`STORE_`)

| Env Var                       | Default | Unit  | File                        | Description                       |
| ----------------------------- | ------- | ----- | --------------------------- | --------------------------------- |
| `STORE_MAX_ACTIVITY_EVENTS`   | `200`   | count | `store/activity.rs`         | Max in-memory activity events     |
| `STORE_SNAPSHOT_THRESHOLD`    | `100`   | count | `store/projection_cache.rs` | Events before projection snapshot |

### Mirror (`MIRROR_`)

| Env Var                      | Default | Unit  | File                        | Description             |
| ---------------------------- | ------- | ----- | --------------------------- | ----------------------- |
| `MIRROR_CURSOR_BATCH_SIZE`   | `2048`  | count | `services/share_service.rs` | Mirror cursor page size |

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
- [ ] Existing `WATCHER_*` env vars renamed to match convention
- [ ] Documentation lists all available env vars with defaults

## Scope Out

- Hot-reloading env vars at runtime (restart required)
- Config file support (env vars only for now)
- UI for configuration management
