# Prompt: Fail a read-mirror cycle up front when the disk cannot hold its plan

## Context

Read `spdd/analysis/GH-395-202611121145-[Analysis]-download-disk-preflight.md` first. It records the
per-filesystem arithmetic, why the check is `statvfs` only, and the behaviour at each edge.

Story: GH-395. This branch stacks on `main` @ `099e07f`, after #398 (PR #403) deleted the staging
export the original arithmetic was sized for.

## What to build

1. **`packages/backend/src/sync/disk_space.rs`** — new module:
   - `available_bytes(path) -> io::Result<u64>`: `libc::statvfs`, `f_bavail × f_frsize` (falling
     back to `f_bsize`), the only syscall boundary.
   - `device_id(path) -> io::Result<u64>`: `st_dev` of the nearest existing ancestor, so a mirror
     root the cycle still has to create is measured against the filesystem it will land on.
   - `plan_total(plan, meta_sizes) -> u64`: `Create`/`Update`/`Rename` contribute their content
     size, `Delete` contributes nothing, an unknown size is left out.
   - `preflight(plan, meta_sizes, data_dir, mirror_root, free) -> Result<(), PreflightError>` and
     `preflight_with_devices(..., device)` so a test drives both filesystem shapes without a mount.
   - `PreflightError` carries `shortfalls()` — `{scope, required, available}` per short filesystem —
     and its `Display` names both numbers per filesystem.

2. **`packages/backend/src/app_state.rs`** — `pub data_dir: PathBuf`, set in
   `packages/backend/src/startup.rs` where the value is already in scope, and in the three test
   `AppState` literals (`tests/common/test_download_cluster.rs`, `tests/multi_source_download.rs`,
   `tests/join_pipeline_tests.rs`).

3. **`packages/backend/src/services/share_service.rs`** — call the preflight in
   `sync_read_mirror_once` after the plan and `meta_sizes` exist and before the first
   `fetch_blob_multi_source`; a failure returns `Err`, which the existing caller turns into one
   `set_error`.

4. **`packages/backend/tests/disk_preflight.rs`** — a cycle whose plan declares one petabyte fails
   with the preflight error, no blob fetched, no destination file or temp file, no conflict row; a
   cycle whose file has no size entry still mirrors it.

5. **`specs/sync-reconciliation.md`** — § "Disk Preflight" with SYNC-011 and its bound tests.

## Constraints

- No config knob: the preflight is unconditional.
- `statvfs` only. No `fallocate`, no reservation file, no new crate.
- The per-file `ENOSPC` path stays the backstop and is not replaced.
- English in code, comments, commits and the PR body; comments state the present, never history.
- `cargo fmt --check`, `clippy --tests -D warnings`, `pnpm test:backend` must pass.
