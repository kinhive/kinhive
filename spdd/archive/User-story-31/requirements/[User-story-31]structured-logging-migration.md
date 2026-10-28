# User Story 31: Structured Logging Migration (println → tracing)

## Status

- State: Done
- Readiness: Complete — all println/eprintln migrated to tracing macros
- Priority: Medium (observability improvement)
- Depends on: None

## Story

As a backend operator,
I want all diagnostic output to flow through `tracing` with structured fields,
so that I can filter logs by level, module, and context without parsing free-text println output.

## Problem

The backend has 47 `println!` / `eprintln!` calls using ad-hoc `[module]` prefixes for context. These go directly to stdout/stderr with no:

- Level filtering (info vs warn vs error)
- Structured fields (peer_id, share_id, etc.)
- Span context (request tracing, operation correlation)
- Runtime configurability (e.g., `RUST_LOG=backend_rs::auth=debug`)

The `tracing` crate is already a dependency and used in 6 domain reducer files for `tracing::warn!` on unknown variants, but no subscriber is installed — those warnings currently vanish silently.

## Implementation Plan

### Phase 1: Install tracing-subscriber

- Add `tracing-subscriber` with `env-filter` feature to Cargo.toml
- Initialize `tracing_subscriber::fmt()` with `RUST_LOG` env filter in `main.rs`
- Default filter: `info` for `backend_rs`, `warn` for dependencies
- Verify: existing `tracing::warn!` calls in reducers now produce output

### Phase 2: Migrate auth + config modules

- `src/auth.rs`: 6 println → `tracing::info!` / `tracing::warn!` with `peer_id`, `alpn` fields
- `src/config.rs`: 10 println → single `tracing::info!` call with all config values as fields
- Count: 16 calls

### Phase 3: Migrate services + handlers

- `src/services/share_service.rs`: 6 eprintln → `tracing::error!` / `tracing::warn!` with `share_id`, `label` fields
- `src/services/peer_service.rs`: 5 println/eprintln → `tracing::info!` / `tracing::error!` with `peer_id` fields
- `src/handlers/join_pipeline.rs`: 4 eprintln → `tracing::error!` with `ticket_id`, `share_id` fields
- `src/lib.rs`: 5 println/eprintln → `tracing::info!` / `tracing::error!`
- Count: 20 calls

### Phase 4: Migrate fs/watcher + protocol

- `src/fs/watcher.rs`: 2 macro-based eprintln → tracing with `doc_id` field
- `src/fs/notify_adapter.rs`: 3 eprintln → `tracing::error!` / `tracing::warn!`
- `src/protocol/entitlement_claim.rs`: 4 eprintln → `tracing::error!` with `ticket_id`, `entitlement_id` fields
- `src/store/ticket_store.rs`: 1 eprintln → `tracing::warn!`
- Count: 10 calls

### Phase 5: Cleanup

- Remove all remaining `println!` / `eprintln!` calls (should be 0)
- Add `#![warn(clippy::print_stdout, clippy::print_stderr)]` to lib.rs to prevent regression
- Update README with `RUST_LOG` configuration section

## Mapping Convention

| Current pattern                                 | tracing level     | When                         |
| ----------------------------------------------- | ----------------- | ---------------------------- |
| `println!("[module] Accepted/Whitelisted...")`  | `tracing::info!`  | Normal operation             |
| `println!("[config] ...")`                      | `tracing::info!`  | Startup configuration        |
| `eprintln!("[module] Failed...")`               | `tracing::error!` | Recoverable errors           |
| `eprintln!("[module] error: ...")`              | `tracing::error!` | Operation failures           |
| `println!("[auth-enforce] Cascade-removed...")` | `tracing::info!`  | Periodic enforcement results |
| `println!("Backend API server listening...")`   | `tracing::info!`  | Server lifecycle             |

## Acceptance Criteria

- [ ] `tracing-subscriber` installed with `env-filter` feature
- [ ] All 47 println/eprintln calls migrated to tracing macros
- [ ] Structured fields used (no string interpolation for IDs)
- [ ] `RUST_LOG` filter works at runtime
- [ ] `#![warn(clippy::print_stdout, clippy::print_stderr)]` enforces no regressions
- [ ] Default log output is human-readable (fmt subscriber, not JSON)
- [ ] All existing tests pass

## Scope Out

- JSON log format (future: add `tracing-subscriber` JSON layer behind feature flag)
- OpenTelemetry / distributed tracing integration
- Log rotation or file output (rely on container/systemd journal)
- Span-based request tracing for HTTP handlers (future enhancement)

## Archive

- archived: 2026-10-28
