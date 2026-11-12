# Prompt: Selective sync via a local `.kinhive-select`

## Context

Read `spdd/analysis/GH-309-202611121330-[Analysis]-selective-sync.md` first. It records the
settled forks, the projection shape and the demotion arithmetic.

Story: GH-309. This branch stacks on `main` @ `eba657b`.

## What to build

1. **`packages/backend/src/fs/ignore_patterns.rs`** — `SELECT_FILE_NAME` and `SelectionMatcher`
   over the existing `IgnoreRules`: `load`, `refresh`, `selects_rel`, `selects_wire`. The root
   selection file is never selected.

2. **`packages/backend/src/store/mirror_state/mod.rs`** — `PathKind::Available`; the cursor and
   `list_mirrored_entries_sorted` read `mirrored` and `available`; `list_available_entries`.

3. **`packages/backend/src/reconciler/`** — `SelectionMatcher` threaded through
   `ReconciliationInput`, `plan_reconciliation*` and `reconcile_sorted`;
   `ReconciliationAction::MarkAvailable` and `Forget`; a selection-aware `reconcile_both`, and
   `push_delete` emitting `Forget` for an `Available` row.

4. **`packages/backend/src/sync/apply.rs`** — apply `MarkAvailable` as a metadata-only success and
   `Forget` as `FsApplyResultKind::ForgetSuccess`; `action_wire_path` covers both.

5. **`packages/backend/src/sync/blob_demotion.rs`** — `BlobDemotionSet`, keyed `(provider, hash)`,
   `DEMOTION_TTL` 300 s, `MAX_DEMOTED_PAIRS` 256 with least-recently-demoted eviction.

6. **`packages/backend/src/sync/multi_source_download.rs`** — filter demoted pairs out of the
   eligible set; demote on `ProviderFailure::ProviderError(_)` instead of recording a ledger
   failure; clear the pair on success; fall back to `trusted_providers_for_space` when the
   registry has no candidate for a hash.

7. **`packages/backend/src/sync/content_discovery.rs`** — `trusted_providers_for_space`.

8. **`packages/backend/src/services/share_service.rs`** — load the selection each cycle, skip the
   selection file in the local-extra scan, pass the selection to the plan, handle the two new
   actions in the apply loop, and record `ForgetSuccess`.

9. **`packages/backend/src/sync/name_policy.rs`** + **`fs/watcher.rs`** — `LOCAL_ONLY_ROOT_NAMES`
   and `is_local_only_root_path`, consulted by the publish path (DOC-KEY-012).

10. **`packages/backend/src/api_types.rs`**, **`handlers/shares.rs`**, **`routes.rs`** —
    `AvailableEntryRecord` and `GET /api/shares/{id}/available`; regenerate the OpenAPI pair and
    `openapi.zod.mts`.

11. **`packages/backend/tests/selective_sync.rs`** — the eleven bound tests.

12. **`specs/sync-reconciliation.md`** — § "Selective Sync" (SYNC-012, SYNC-013), DOC-KEY-012
    naming the selection file; **`specs/watcher-behavior.md`** — WATCH-010.

## Constraints

- No new config knob: the selection is a file at the mirror root.
- The selection never travels: no wire message carries it.
- The retry ledger's SYNC-009 contract is unchanged.
- English in code, comments, commits and the PR body; comments state the present, never history.
- `cargo fmt --check`, `clippy --tests -D warnings`, `pnpm test:backend`, `pnpm build:web` and
  `pnpm check:spec-links` must pass.
