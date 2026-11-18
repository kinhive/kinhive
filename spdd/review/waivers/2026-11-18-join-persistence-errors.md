## Propagate SQLite persistence errors in join_service

### Scope

`packages/backend/src/services/join_service.rs` (`setup_root_path` and `finalize_join`), unit tests
in `packages/backend/src/services/join_service.rs`, and this waiver.

### Why lightweight

Clear-root-cause bugfix: `setup_root_path` logged and swallowed `upsert_read_mirror_root` failures
before starting background read-sync, and `finalize_join` discarded `insert_joined` errors via
`.ok()` before recording `ShareJoined` activity. No API schema, wire format, or living-spec
invariant changes.

### Risk check

Both persistence calls now log via `tracing::error!` and return `AppError::internal(...)` before
subsequent side effects (`start_read_sync_background` and `record_activity`), matching the existing
`upsert_space_author` and `emit_one_strict` error propagation in the same file. Verified with
`cargo fmt --all --check`, `cargo clippy --workspace --tests -- -D warnings`,
`cargo nextest run --workspace --lib`, and relevant backend integration test targets.

### Follow-up

None.
