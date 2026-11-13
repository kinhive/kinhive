# Prompt: Split `services/share_service.rs` along its real seams

## Context

Read `spdd/analysis/GH-326-202611130300-[Analysis]-higher-risk-module-splits.md` first. It records
the item inventory of the file on `main` @ `01d1500`, the seven target modules with their line
counts, and the four one-directional cross-module edges.

Story: GH-326, split 1 of 5. This branch stacks on `main` @ `01d1500`.

## What to build

`packages/backend/src/services/share_service.rs` (2251 lines) becomes
`packages/backend/src/services/share_service/` with:

1. `mod.rs` — `mod` declarations for the seven submodules plus a facade that re-exports exactly the
   18 items that are `pub` today. The module path `crate::services::share_service::<item>` must keep
   resolving for every existing caller.
2. `queries.rs` — `read_meta`, `read_doc_string_key`, `fetch_meta_sizes`, `list_spaces`,
   `resolve_space_author`, `resolve_space_author_from`.
3. `lifecycle.rs` — `CreatedShare`, `create_share`, `remove_share`, `remove_materialized_mirror`,
   `release_share_storage`, `close_all_doc_handles`, `remove_materialized_files`.
4. `invites.rs` — `IssuedTicket`, `create_entitlement_batch`, `issue_ticket`,
   `extend_pending_ticket`.
5. `access.rs` — `is_share_still_authorized`, `evaluate_share_authorization`.
6. `sync_registration.rs` — `rebuild_blob_share_index`, `resume_local_doc_syncs`,
   `start_read_sync_background`, `start_bidirectional_sync`.
7. `mirror_sync.rs` — `record_unsafe_path_conflict`, `sync_read_mirror_once`, `flush_apply_batch`,
   `emit_sync_progress_updated_if_needed`.
8. `conflicts.rs` — `resolve_conflict`, `apply_remote_content`, `make_conflict_path`,
   `resolve_all_conflicts`.

## Constraints

- **Byte-for-byte item bodies.** Move each function, struct and doc comment unchanged apart from
  the visibility of the four helpers the cross-module edges name (`start_bidirectional_sync`,
  `fetch_meta_sizes`, `is_share_still_authorized`, `sync_read_mirror_once` become `pub(super)`).
  No reformatting, no renaming, no logic edit.
- Each submodule imports only what it uses; no `use super::*`.
- Every `emit_strict` / `emit_one` call moves unchanged.
- `handlers/shares.rs` and the 15 test files that name `share_service::…` are not edited by this
  change; the facade is what keeps them compiling.
- English in code and comments; comments state the present, never history.
- `cargo fmt --all --check`, `clippy --tests -D warnings` and `pnpm test:backend` must pass.
