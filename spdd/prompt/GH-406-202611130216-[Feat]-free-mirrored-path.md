# Prompt: Freeing a mirrored path from disk without dropping it from the selection

## Context

Read `spdd/analysis/GH-406-202611130216-[Analysis]-free-mirrored-path.md` first. It records the
settled forks (read-mirror only, `has_watcher` as the discriminator, `Freed` as its own projection
kind) and the per-node wording of the response.

Story: GH-406. This branch stacks on `main` @ `01d1500`.

## What to build

1. **`packages/backend/src/store/mirror_state/mod.rs`** — `PathKind::Freed` with its `as_str` /
   `from_str` arms; the cursor and `list_mirrored_entries_sorted`-sibling cursor read `freed` too;
   `list_freed_entries`.

2. **`packages/backend/src/reconciler/engine.rs`** — `ReconciliationAction::MarkFreed`; a
   `(Freed, _)` arm in `reconcile_both` that emits `MarkFreed` on a hash change and nothing
   otherwise; `push_delete` emits `Forget` for a `Freed` row as it already does for `Available`.

3. **`packages/backend/src/sync/apply/dispatch.rs`** — apply `MarkFreed` as a metadata-only
   success carrying `PathKind::Freed`; `outcome.rs::action_wire_path` and
   `sync/disk_space.rs::planned_path` cover it.

4. **`packages/backend/src/services/share_service.rs`** — the two action-shape matches treat
   `MarkFreed` as content-free.

5. **`packages/backend/src/services/mirror_free.rs`** — `free_path` (refuse a watched share, resolve
   the local name through the name map, remove the file through `SafeRoot`, mark the row `Freed`,
   report the bytes and whether the blob is still stored) and `restore_path` (read the document's
   current version, fetch through `fetch_blob_multi_source`, write through `SafeRoot`, flip the row
   to `Mirrored`); `free_note` for the per-node wording.

6. **`packages/backend/src/api_types.rs`**, **`handlers/mirror_paths.rs`**, **`routes.rs`** —
   `ShareFreePathInput`, `ShareFreePathResponse`, `ShareRestorePathResponse`, `FreedEntryRecord`;
   `POST /api/shareFreePath`, `POST /api/shareRestorePath`, `GET /api/shares/{id}/freed`;
   register each handler in all three OpenAPI places and regenerate the artifacts.

7. **`packages/backend/src/handlers/selection.rs`** — `manifest_paths` includes freed rows, so a
   freed path still counts as selected.

8. **`packages/backend/src/store/activity.rs`** — `PathFreed` and `PathRestored` activity kinds.

9. **`packages/backend/tests/mirror_free.rs`** — the eight bound tests;
   `reconciler/plan.rs` — `a_freed_path_is_not_replanned`,
   `a_freed_path_that_disappears_is_forgotten`.

10. **`specs/sync-reconciliation.md`** — § "Freeing a Mirrored Path" (SYNC-017, SYNC-018);
    **`specs/api-surface.md`** — the three new routes; **`docs/12-joiner-quickstart.md`** — the
    joiner-facing section.

## Constraints

- `Freed` is an app-local projection kind, never a protocol type.
- A freed path must not reach the `(Available, true)` arm: that arm is what re-materializes a path.
- The response must not promote "the blob always stays" into a protocol rule: it is a per-node
  consequence of serving being off by default.
- No new config knob.
- English in code, comments, commits and the PR body; comments state the present, never history.
- `cargo fmt --check`, `clippy --tests -D warnings`, `pnpm test:backend`, `pnpm build:web` and
  `pnpm check:spec-links` must pass.
