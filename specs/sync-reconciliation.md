# Spec: Sync and Reconciliation

> Living specification — always reflects current expected behavior. Updated in the same PR that changes behavior.

## § Read-Only Mirror Sync Lifecycle

<!-- Informed by: reconciler.rs (historical), backend.instructions.md -->

Read-sync progresses through phases:

1. `discovering-local-state` — scanning local filesystem for existing files
2. `fetching-manifest` — downloading document entries from the owner
3. `applying-plan` — writing/deleting files per the reconciliation plan
4. `completed` — sync finished successfully
5. `error` — sync failed (with error message)

Per-file errors are recorded as conflicts (fault-tolerant — sync continues for other files).

### Share Sync Lifecycle Matrix

A `live-sync` cycle runs the phases above; `completed` and `error` are per-cycle outcomes inside `live-sync`, and `resumed` is the state after a process restart re-enters `live-sync` from persisted state. The `restart` column states the resume behavior proven by `packages/backend/tests/joiner_restart.rs` and the startup restoration in § "Watcher Restoration on Startup" (SYNC-001).

| State       | `join`                                                                                                                                               | `restart`                                                                                                                      | `watcher-event`                                                                                                                                              |
| ----------- | ---------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `joined`    | The join starts the pipelines: watcher first on Write-capable spaces, `start_read_sync_background` on Read — `join_pipeline_tests.rs`, `api_sync.rs` | Persisted roots restore at startup: read-sync restarted (Read), watcher restored (Write) (SYNC-001) — `joiner_restart.rs`      | A local change becomes a doc entry plus a `mirror_state` record before the write completes (Write-capable only) — `packages/backend/src/fs/watcher.rs` tests |
| `live-sync` | A repeat join short-circuits at ticket consumption (already bound) and leaves the running cycle alone — `join_pipeline_tests.rs`                     | The in-flight cycle dies with the process; startup restarts sync and the next cycle converges (SYNC-001) — `joiner_restart.rs` | Recorded in `mirror_state` first; the next cycle's plan skips its own write — `packages/backend/src/fs/watcher.rs` tests                                     |
| `resumed`   | Already joined: ticket consumption short-circuits and no second pipeline starts — `join_pipeline_tests.rs`                                           | Same restoration as `joined` × `restart`, idempotent across repeated restarts (SYNC-001) — `joiner_restart.rs`                 | Same as `live-sync` × `watcher-event`: watchers keep running and events keep applying — `packages/backend/src/fs/watcher.rs` tests                           |

## § Bidirectional Sync

<!-- Informed by: [User-story-5], [User-story-11] -->

For Write-capable Spaces, bidirectional sync combines:

1. **Watcher** (local→doc): monitors filesystem for changes, writes entries to the iroh document, and records each write in `mirror_state` to prevent read-sync from re-downloading its own writes (see `specs/watcher-behavior.md § Watcher Origin Tracking`)
2. **Read-sync** (doc→local): pulls remote document changes to local filesystem

When a Write-capable Space is created, joined, or restored at startup with a root path, the watcher starts first and reports when its initial baseline scan has completed. Read-sync is started only after that readiness signal succeeds, bounded by the configured watcher initial-scan timeout. This prevents read-sync from downloading files that already exist locally but have not yet been recorded in `mirror_state` by the watcher baseline.

Read-only Spaces are not gated because they do not run a local→doc watcher.

## § Sync Lifecycle

<!-- Informed by: [User-story-5], [User-story-11], [User-story-107] -->

`SyncState`/`SyncEvent` (`packages/backend/src/domain/sync_reducer.rs`) track each share's sync activity: `Idle`, `Watching`, `ReadSyncing { processed_items, total_items }`, `Bidirectional`, `Stopped` (terminal), `Unknown` (forward-compat: an unknown event is skipped and an unknown state no-ops — UNBOUND on the sync side). Cells cite `reducer_tests::<test>` (`packages/backend/tests/reducer_tests.rs`) or read `UNBOUND`; the `restart` column is startup restoration (SYNC-001, § "Watcher Restoration on Startup") at pipeline level. Batch coverage: `full_lifecycle_batch`, `bidirectional_sync_emits_both_sync_events`, and the `*_event_has_correct_stream_and_type` shape tests.

| State           | `watcher-start`                                    | `read-sync-start`                                  | `progress-update`                                   | `watcher-stop`                                                       | `read-sync-stop`                                                | `all-stop`                                            | `restart`                                                                                            |
| --------------- | -------------------------------------------------- | -------------------------------------------------- | --------------------------------------------------- | -------------------------------------------------------------------- | --------------------------------------------------------------- | ----------------------------------------------------- | ---------------------------------------------------------------------------------------------------- |
| `Idle`          | `Watching` — `idle_to_watching`                    | `ReadSyncing` — `idle_to_read_syncing`             | `InvalidTransition` — UNBOUND                       | ignored — `idle_ignores_partial_stop_events`                         | ignored — `idle_ignores_partial_stop_events`                    | `Stopped` — `idle_all_stopped_transitions_to_stopped` | nothing to restore — UNBOUND                                                                         |
| `Watching`      | `InvalidTransition` — UNBOUND                      | `Bidirectional` — `watching_to_bidirectional`      | `InvalidTransition` — UNBOUND                       | `Idle` — `watching_stopped_to_idle`                                  | `InvalidTransition` — UNBOUND                                   | `Stopped` — `all_stopped_from_watching`               | watcher restored (SYNC-001) — `joiner_restart::owner_restart_resumes_live_sync_for_existing_share`   |
| `ReadSyncing`   | `Bidirectional` — `read_syncing_to_bidirectional`  | `InvalidTransition` — UNBOUND                      | counters update — `progress_update_in_read_syncing` | `InvalidTransition` — UNBOUND                                        | `Idle` — `read_sync_stopped_to_idle`                            | `Stopped` — `all_stopped_from_read_syncing`           | read-sync restarted (SYNC-001) — `joiner_restart::joiner_restart_resumes_doc_sync`                   |
| `Bidirectional` | `InvalidTransition` — UNBOUND                      | `InvalidTransition` — UNBOUND                      | no-op — `progress_update_in_bidirectional_is_noop`  | `ReadSyncing` — `bidirectional_watcher_stopped_becomes_read_syncing` | `Watching` — `bidirectional_read_sync_stopped_becomes_watching` | `Stopped` — `all_stopped_from_bidirectional`          | both restored (SYNC-001) — `joiner_restart::both_peers_restart_resumes_live_sync_for_existing_share` |
| `Stopped`       | rejected (terminal) — `stopped_rejects_all_events` | rejected (terminal) — `stopped_rejects_all_events` | rejected (terminal) — `stopped_rejects_all_events`  | rejected (terminal) — `stopped_rejects_all_events`                   | rejected (terminal) — `stopped_rejects_all_events`              | rejected (terminal) — `stopped_rejects_all_events`    | the removal stop sequence replays to `Stopped` — `remove_share_stop_sequence_replays_to_stopped`     |

## § Watcher Behavior

<!-- Informed by: [User-story-5], [User-story-10] -->

The `WatcherManager` spawns one background task per document:

- First attempts OS-native file watching (via `notify` crate) with 500ms debounce
- Falls back to adaptive polling if OS-native watching fails (intervals in `specs/watcher-behavior.md` § OS-Native Watching)
- Watches the Space's root path recursively
- On detected changes: scans directory, computes file hashes, writes new/changed entries to the iroh document

## § Reconciliation (LWW Conflict Resolution)

<!-- Informed by: spdd/analysis/01-content-sharing-design.md, reconciler.rs -->

iroh-docs uses CRDT semantics with Last-Write-Wins (LWW) for same key:

- Multiple adds from different peers are merged automatically
- Deletes are replicated via tombstones
- The latest timestamp wins for concurrent edits to the same key
- Both content blobs are preserved even when metadata conflicts

## § Peer Path Safety

<!-- Informed by: packages/backend/src/sync/safe_path.rs, packages/backend/src/sync/wire_path.rs, https://github.com/kinhive/kinhive/issues/186 -->

**Trust boundary TB-DOC-KEY** (peer-supplied doc keys → filesystem paths). Validation contract: a key payload parses as a canonical relative path (no `..`, no absolute or rooted components, no NUL, no trailing separator), the materialized location stays under the share root even through symlinks, and a violation is recorded as a sync conflict and never written. Enforcing test modules: `sync::safe_path::tests`, `sync::safe_root::tests`, `sync::apply::tests` (unit) and `packages/backend/tests/api_compat.rs`.

Doc keys received from remote peers (`file:<path>`) are attacker-controlled and are never used as filesystem paths verbatim. The `file:` payload is a **TB-DOC-KEY v2 wire path**: a byte string in canonical form (Story 71). Two layers enforce it — the grammar (`SafeRelativePath::parse`, byte-based and canonical-only, plus the lossless producer encoder `wire_path_from_local` in `packages/backend/src/sync/`) and containment (`SafeRoot`, which keeps the joined location under the mirror root even through symlinks).

Normative rules:

- **DOC-KEY-001 (MUST).** A wire path is accepted only in canonical form: one or more non-empty segments separated by single `/`, no leading or trailing `/`, no `.` or `..` segment, no NUL byte. Parsing is the identity on success. A non-canonical key (`a//b`, `./a/b`, `a/b/`) is rejected — never normalized — and recorded as an `incoming_shared_path_blocked` conflict. Enforcing tests: `sync::safe_path::tests`, `sync::apply::tests::non_canonical_paths_are_rejected_without_touching_the_filesystem`. <!-- invariant: DOC-KEY-001 -->
- **DOC-KEY-002 (MUST).** Rejection covers cage escapes and non-canonical form (DOC-KEY-001), the wire bounds (DOC-KEY-003), and names that are not valid UTF-8. Everything a given OS legitimately allows as a name _and_ that survives a UTF-8 round trip is legal on the wire — `\`, `:`, control characters, trailing dots or spaces, reserved Windows device names — and round-trips byte for byte. Non-UTF-8 bytes are refused at the grammar: such a name can only be created on a byte-name filesystem, and neither the JSON API surface nor the text selection file can carry it, so accepting it would promise a replication path no client can address. OS-level hazards of the accepted names are neutralized at materialization time by the per-OS name policy, never by wire rejection. Enforcing tests: `sync::safe_path::tests::accepts_names_that_any_os_legitimately_allows`, `sync::safe_path::tests::rejects_non_utf8_name_bytes`, `sync::apply::tests::awkward_but_legal_names_materialize_verbatim`. <!-- invariant: DOC-KEY-002 -->
- **DOC-KEY-003 (MUST).** Wire bounds: at most 1020 bytes per segment, 16 KiB per path payload (separators included), and 256 segments. Enforcing test: `sync::safe_path::tests::enforces_wire_bounds_exactly`. <!-- invariant: DOC-KEY-003 -->
- **DOC-KEY-004 (MUST).** The producer encodes local names losslessly (`wire_path_from_local`): name bytes verbatim — no backslash rewriting, no U+FFFD substitution, no Unicode normalization. Distinct local names produce distinct keys that all satisfy DOC-KEY-001. A local name that is not valid UTF-8 has no wire form at all: the producer does not publish it and reports the skip, because the JSON API and the text selection file could never address the path. Enforcing tests: `sync::wire_path::tests`, `fs::watcher::tests::relative_paths_carry_name_bytes_verbatim`. <!-- invariant: DOC-KEY-004 -->
- **DOC-KEY-005 (MUST).** Before any key payload reaches the filesystem it is parsed into `SafeRelativePath`; every filesystem operation then runs through the mirror root's directory handles (DOC-KEY-006), and conflict resolution (`POST /api/conflicts/resolve`) applies the same validation. A rejected key produces a conflict row and never a filesystem write. Enforcing tests: `sync::apply::tests` (traversal, absolute, NUL and rename escapes). <!-- invariant: DOC-KEY-005 -->
- **DOC-KEY-006 (MUST).** Materialization is handle-bound containment: every create, write, rename and delete is performed relative to open directory handles of the mirror root, resolving each path component with `openat2(RESOLVE_IN_ROOT | RESOLVE_NO_SYMLINKS)` where the kernel supports it and with `openat(O_NOFOLLOW)` walks otherwise. A symlink anywhere in the parent chain or at the target refuses the operation — inside the root or outside, following the story's decision to treat every symlink as a conflict — and the entry is recorded as not materialized with reason `ContainmentRefused`. The guarantee holds under symlink races: a directory swapped for a symlink mid-operation cannot redirect any write, and nothing outside the root is ever created, modified or removed. Enforcing tests: `sync::safe_root::tests` (`refuses_writes_through_symlinked_parents`, `refuses_symlink_targets_inside_and_outside_the_root`, `removal_is_handle_bound`) and `sync::apply::tests` (`writes_through_or_onto_symlinks_are_refused`, `delete_through_symlinked_parent_is_refused`, `rename_through_symlinked_parent_is_refused`, `rename_from_symlink_is_refused_without_materializing_destination`, `symlink_race_cannot_redirect_writes_outside_the_root`). <!-- invariant: DOC-KEY-006 -->
- **DOC-KEY-007 (MUST).** Every file write creates a fresh inode in a temporary file and renames it into place; creates use `renameat2(RENAME_NOREPLACE)` so an occupied name is never silently replaced. A hardlink to a file outside the root therefore keeps its content while the mirror entry gets the new one. A `Rename` moves the existing file (content unchanged — the action exists to avoid re-downloading), drops the renamed-from `mirror_entries` row in the same sync cycle, and falls back to write-then-delete only when the rename itself fails without a containment refusal; deleting an already-gone entry converges as success. Enforcing tests: `sync::safe_root::tests` (`hardlinked_outside_files_are_never_written_through`, `create_new_never_replaces_an_existing_entry`), `sync::apply::tests` (`hardlinks_to_outside_files_are_not_written_through`, `write_failure_returns_error_result`, `delete_not_found_is_treated_as_success`, `rename_writes_new_path_and_removes_old`, `rename_falls_back_to_write_and_delete_when_rename_fails`, `rename_when_source_already_missing_converges_as_success`), and `packages/backend/tests/mirror_reconciliation.rs` (`rename_cycle_deletes_old_mirror_state_row_in_same_cycle`). <!-- invariant: DOC-KEY-007 -->
- **DOC-KEY-008 (MUST).** `U+F000` is the reserved private-use marker. Collision aliases embed exactly one bare marker, and every occurrence of the marker in a source name is escaped in turn (doubled on byte targets, prefixed on Windows-style targets), so the mapping is injective and a real source name can never claim an alias's local name — not even a name crafted to look like one. The display form of an alias strips the marker (`<stem> (case conflict N)<ext>`). Enforcing tests: `sync::name_policy::tests` (`alias_names_cannot_be_claimed_by_source_names`), `sync::name_map::tests` (`alias_display_names_cannot_be_claimed_by_real_names`), `sync::apply::tests` (`real_names_never_claim_an_alias_name`). <!-- invariant: DOC-KEY-008 -->
- **DOC-KEY-009 (MUST).** Local names are produced by `LocalNamePolicy`, never by naive decoding. On POSIX targets name bytes materialize verbatim except for the DOC-KEY-008 marker escape. On Windows-style targets the reversible PUA mapping table applies: forbidden characters (`< > : " \ | ? *`, control characters) map to `U+F000 + <char>`, trailing dots and spaces map to `U+F02E`/`U+F020`, and reserved device names (`CON`, `PRN`, `AUX`, `NUL`, `CLOCK$`, `CONIN$`, `CONOUT$`, `COM1`–`COM9`, `LPT1`–`LPT9`) map their first character to `U+F000 + <char>`. Every non-identity mapping is recorded in the name map with its reason and warned about; nothing is ever blocked for its name alone. Enforcing tests: `sync::name_policy::tests` (`posix_mapping_is_verbatim_except_reserved_marker`, `windows_mapping_is_reversible_and_injective`). <!-- invariant: DOC-KEY-009 -->
- **DOC-KEY-010 (MUST).** On a root that is case- or normalization-insensitive (probed per root; tests inject the probe result), a name that would collide with an existing sibling is materialized under the alias `<stem> (case conflict N)<ext>` with the smallest free `N`, and the first name keeps its plain form. The alias is recorded as a name-map row with reason `CaseCollision` or `NormalizationCollision` and warned about; recorded mappings win on later syncs so a wire path keeps its local name, and both write-forward operations and conflict resolutions resolve wire paths through the same segment-by-segment `resolve_wire_path` walk so children of aliased directories land inside the aliased directory. Enforcing tests: `sync::name_map::tests` (`fold_collision_aliases_the_newcomer_and_records_the_reason`, `recorded_mappings_are_stable_across_syncs`, `child_under_recorded_directory_alias_resolves_into_aliased_directory`, `an_empty_name_map_on_a_case_sensitive_root_is_the_identity`), `sync::apply::tests` (`case_collisions_alias_the_newcomer_and_list_a_compat_row`), `sync::name_policy::tests` (`collision_detection_respects_root_capabilities`, `probe_reports_the_roots_real_case_semantics`, `probe_reports_the_roots_real_normalization_semantics`), `packages/backend/tests/reshare_write_forward.rs` (`downstream_put_and_delete_resolve_through_aliased_parent_directory`), `packages/backend/tests/api_conflicts.rs` (`resolve_conflict_keep_remote_writes_into_aliased_parent_directory`). <!-- invariant: DOC-KEY-010 -->
- **DOC-KEY-011 (MUST).** A real source name whose display form equals an existing alias's display form materializes under its own distinct local name (the marker makes collision impossible by construction) while the alias keeps its mapping and target; both a name-map row and an `AliasNameCollision` compatibility warning are recorded. The per-share compatibility list is exposed at `GET /api/shares/{id}/compat` with the story's reason codes and includes every not-materialized entry. Enforcing tests: `sync::apply::tests` (`real_names_never_claim_an_alias_name`), `packages/backend/tests/api_compat.rs` (`share_compat_lists_aliases_and_not_materialized_entries`). <!-- invariant: DOC-KEY-011 -->
- **DOC-KEY-012 (MUST).** Reverse mapping is table-driven only: the watcher maps a local path back to its wire form through recorded name-map rows (exact match, then the longest claiming directory prefix), so a local edit of an alias is emitted under its original key and aliases never echo back as new keys. Unrecorded names map to themselves, and reserved local-only names (write temporaries `.bl-tmp-*`, name-policy probes `.bl71-probe-*`, and the root read-mirror selection file `.kinhive-select`) are never published. Enforcing tests: `fs::watcher::tests` (`aliased_names_reverse_map_to_their_original_keys`), `store::mirror_state::tests` (`name_map_round_trips_and_reverses_aliases`), `sync::name_map::tests` (`reverse_mapping_uses_rows_only`), `sync::apply::tests` (`deletes_resolve_through_the_name_map`), `sync::name_policy::tests` (`the_selection_file_is_reserved_at_the_root_only`), `fs::watcher::tests` (`the_selection_file_is_never_published_from_a_share_root`). <!-- invariant: DOC-KEY-012 -->

Flow: every manifest key is parsed into a validated relative path at ingestion (`packages/backend/src/services/share_service/mirror_sync.rs`); rejected and not-yet-mirrorable keys are skipped and recorded as `incoming_shared_path_blocked` conflicts. The apply step (`packages/backend/src/sync/apply.rs`) parses every action path again, resolves its local name through the name map and the local name policy (DOC-KEY-008..010), and materializes it through the root's directory handles (DOC-KEY-006/007): missing parent directories are created inside the root, a symlink anywhere at or inside the target refuses the operation and records the entry as not materialized with a containment reason, and a rename validates both ends and falls back to a write-then-delete only when the rename itself fails. Every alias and every not-materialized entry produces an activity event and a row in the per-share compatibility list (`GET /api/shares/{id}/compat`); the data itself stays in the doc and blob store. On startup `rebuild_blob_share_index` logs the number of `file:` keys the grammar rejects per share; nothing is deleted and previously replicated files stay in place.

## § Disk Preflight

<!-- Informed by: [User-story-18] -->

A read-mirror cycle compares its plan's byte total with the free space on the filesystems it writes to before it fetches anything. The total comes from the `meta:file:` size entries of the planned paths; `Create`, `Update` and `Rename` each contribute their content size, and a `Delete` contributes nothing.

- **SYNC-011 (MUST).** A cycle whose plan cannot fit fails before the first blob is fetched, with one error naming the required and the available bytes per filesystem. The data dir (the blob store's copy) and the mirror root (each destination's temporary file) are both measured; when they resolve to one filesystem the requirement is twice the plan total, because both copies persist after the cycle. A planned path with no `meta:file:` size entry is left out of the total, so the total is a lower bound and an unknown size never fails a cycle. The preflight reserves no blocks and the per-file `ENOSPC` path stays the backstop. Bound tests: `a_plan_larger_than_the_shared_filesystem_fails_naming_both_numbers`, `separate_filesystems_are_compared_individually`, `a_plan_with_no_size_entry_is_a_lower_bound`, `a_cycle_whose_plan_cannot_fit_fails_before_fetching`, `a_cycle_with_an_unknown_size_still_mirrors`. <!-- invariant: SYNC-011 -->

## § Selective Sync

<!-- Informed by: https://github.com/kinhive/kinhive/issues/309 -->

A read-mirror root may carry a `.kinhive-select` file. It is **local policy, not a right**: it decides which paths of a joined Space this node downloads, and it changes nothing about what the node is authorized to read. The name is deliberately not `.kinhiveignore`, which already means "do not publish" on a write-capable share; one word must not carry two meanings depending on capability. The file is an inclusion list (SYNC-015).

The file is re-read at the start of every cycle, so inclusion is decided from the current file each time — turning the selection off re-plans the paths from the document, with no cursor to rewind and no watermark to store.

- **SYNC-012 (MUST).** A manifest path the selection does not include is never fetched and never materialized, and its metadata still syncs: `mirror_entries` holds a row with the content hash and revision under `PathKind::Available`, so "available, not on disk" is distinguishable from "never selected" (`GET /api/shares/{id}/available`). Adding the path to the selection materializes it on the next cycle. A path already mirrored when the selection starts excluding it keeps its file and its row — nothing is deleted and no tombstone is written — and a path that is absent because of the selection never produces a delete or a tombstone, on a read share or a write share: a row with no local file behind it is dropped (`ReconciliationAction::Forget`) rather than deleted. A blob shared by an included and a selected-out path is fetched once. The selection file is never published and never mirrored: it is a reserved local-only name at the share root (DOC-KEY-012) and appears in no document key. Enforcing tests: `packages/backend/tests/selective_sync.rs` (`a_selected_out_path_is_never_fetched`, `selection_metadata_stays_visible`, `removing_a_pattern_materializes_the_path`, `ignoring_a_synced_path_keeps_the_file`, `a_selected_out_path_produces_no_tombstone`, `a_shared_blob_is_fetched_once`, `the_selection_file_is_never_published`), `fs::selection::tests` (`an_empty_file_selects_nothing_but_a_missing_file_selects_all`, `the_selection_file_is_never_selected`), `reconciler::plan::tests` (`a_selected_out_manifest_path_is_marked_available`, `an_available_path_is_fetched_once_the_selection_includes_it`, `an_available_path_tracks_the_owner_version_without_fetching`, `a_newly_excluded_mirrored_path_is_left_alone`, `an_available_path_that_disappears_is_forgotten`, `a_selected_out_path_is_never_renamed_into_place`). <!-- invariant: SYNC-012 -->
- **SYNC-013 (MUST).** A provider that answers "I do not have this blob" is demoted for that hash only, in a bounded `(provider, hash)` set with a TTL — never in the retry ledger, whose SYNC-009 contract means "peer unreachable". The wire cannot say it directly: a missing entry makes `export_bao_impl` answer `NotFound` and `HandleGetError::code()` maps every non-`ClientError` to `ERR_INTERNAL`, so the signal is `ProviderError(3)`. The demoted pair is skipped for the TTL and does not trigger repeated fetch attempts; a success on any hash clears nothing for other hashes; the set holds at most 256 pairs, evicting the least recently demoted at the cap. Because a granted peer holds the manifest without necessarily holding every blob in it, provider registration is a candidate set: the first fetch for a hash falls back to trying every trusted provider of the space once, and the demotion set narrows it. <!-- invariant: SYNC-013 -->
  - Bound tests: `packages/backend/tests/selective_sync.rs` (`a_missing_blob_demotes_one_hash_not_the_provider`, `the_demotion_set_is_bounded`, `the_retry_ledger_still_means_unreachable`), `sync::blob_demotion::tests` (`a_demoted_pair_expires_after_the_ttl`, `demotion_is_per_hash`, `the_set_is_bounded_and_evicts_the_least_recent`).
- **SYNC-015 (MUST).** `.kinhive-select` is an inclusion list. `+ path` includes, `- path` excludes, and the most specific matching rule wins — more matched path segments beats fewer, and on a tie the later rule wins. No directory prunes its subtree, so a `-` below a `+` carves out an exception and a `+` below a `-` restores one. A `+` naming a directory is recursive and open-ended: it covers every path below it, including paths published after the selection was written. A `+` naming a file is exact: a file published beside it is not selected. A path no rule names is not selected. A rule without `+`/`-` is a parse error reported with the offending line number. Blank lines and `#` comments are skipped; unescaped trailing spaces are stripped while `\\ ` keeps one, and a `\\` inside a rule's path escapes the next character; a file that does not parse selects nothing — a typo must never fall back to downloading the whole Space — while a missing file still selects everything and an empty file selects nothing. The grammar is deliberately asymmetric with `.kinhiveignore`, which keeps gitignore's subtree pruning: a negation below an excluded directory must not publish what the owner considered hidden, while download selection has to express "this folder minus one subfolder" and "exactly these files". Enforcing tests: `packages/backend/tests/selective_sync.rs` (`a_folder_rule_picks_up_files_published_later`, `a_file_rule_does_not_pick_up_new_siblings`, `a_negation_inside_an_included_folder_carves_out_a_subtree`, `an_unparseable_selection_downloads_nothing`), `fs::selection::tests` (`a_folder_rule_is_recursive_and_a_file_rule_is_exact`, `the_most_specific_rule_wins_without_pruning`, `malformed_files_name_the_offending_line`, `an_escaped_space_is_part_of_the_path`, `an_empty_file_selects_nothing_but_a_missing_file_selects_all`, `the_selection_file_is_never_selected`, `an_unparseable_file_selects_nothing_and_keeps_the_error`, `refresh_tracks_rule_changes`). <!-- invariant: SYNC-015 -->
- **SYNC-016 (MUST).** The selection is readable and writable through the API, and the file stays the source of truth: `GET /api/shares/{id}/selection` answers the stored text, one row per rule with the number of manifest paths it matches and whether a later rule overrides it, and the selected/excluded path counts of the effective selection — with no file present, every manifest path counts as selected, because that is what the cycle downloads. `PUT /api/shares/{id}/selection` validates the submitted text before writing, writes it atomically inside the mirror root through the containment-checked root handle, and answers the same shape plus the paths the change starts and stops downloading. A rejected text writes nothing. Enforcing tests: `packages/backend/tests/selection_api.rs` (`selection_round_trips_through_the_api`, `an_empty_selection_file_selects_nothing_but_a_missing_one_selects_all`, `an_invalid_selection_is_rejected_without_writing`, `a_share_without_a_mirror_root_answers_404`). <!-- invariant: SYNC-016 -->

## § Freeing a Mirrored Path

<!-- Informed by: https://github.com/kinhive/kinhive/issues/406 -->

A read mirror may hold a path the user no longer needs on disk while still wanting it in the selection. Freeing is that action: it removes the local file and keeps the path in the manifest, so reclaiming disk does not mean dropping the path and re-fetching it later.

Freeing is a **local disk decision**, not a right: it changes nothing about what this node is authorized to read, and it needs no protocol permission. The Space's blob store is untouched — the projection row keeps its content hash, so the reclaim live set still counts the blob — and the row moves to `PathKind::Freed`, which keeps the content hash and revision without a local file behind it. `Freed` is an app-local projection kind, never a protocol type.

- **SYNC-017 (MUST).** `POST /api/shareFreePath` with `{shareId, relativePath}` removes the mirrored file from the read-mirror root, leaves the Space's blob store untouched, and marks the row `Freed`. The response states the bytes actually freed and whether this node still stores the content, worded as a per-node consequence of serving being off by default — a read mirror serves no content unless it activates serving, so the retained blob is a local fetch cache and a possession proof, never a guarantee to other peers. The endpoint **refuses a write-capable share** with one error naming why: the watcher on such a share watches the same root, and its full scan treats "tracked but not on disk" as removed, so freeing there would publish a tombstone and delete the path for the owner and every member. `WatcherManager::has_watcher` is the check, not the presence of a read-mirror root, which `start_bidirectional_sync` persists too. Freeing a path that is not mirrored, or whose file is already gone, succeeds idempotently and records no conflict; freeing one path never touches another path that shares its content hash. <!-- invariant: SYNC-017 -->
- **SYNC-018 (MUST).** A freed path is not re-materialized by a sync cycle: the reconciler emits no `Create` for a `Freed` row, because `Create` is what a selection change uses to materialize an `Available` row and reusing that kind would make the next cycle undo the free. An owner version published while the path is freed refreshes the row's content hash and revision (a metadata-only `MarkFreed` action) so a later restore materializes the current version; a path the owner stops sharing is forgotten rather than deleted, exactly like an `Available` row. The path stays in the manifest: `GET /api/shares/{id}/selection` counts it as selected, and `GET /api/shares/{id}/freed` lists it with its content hash and revision, so a selection tree can tell "freed" from "never selected". Restoring is explicit — `POST /api/shareRestorePath` flips the row back to `Mirrored` and materializes the document's current version, and that restore performs no network fetch while the blob is still in this node's store. <!-- invariant: SYNC-018 -->
  - Bound tests: `packages/backend/tests/mirror_free.rs` (`freeing_a_path_leaves_the_blob_in_the_store`, `a_freed_path_is_not_replanned`, `restoring_a_freed_path_fetches_nothing`, `freeing_a_missing_path_is_idempotent`, `freeing_a_path_on_a_write_share_is_refused`, `freeing_a_path_does_not_touch_a_sibling_with_the_same_hash`, `a_freed_path_stays_in_the_selection`, `the_free_response_does_not_promise_a_protocol_guarantee`), `reconciler::plan::tests` (`a_freed_path_is_not_replanned`), `services::mirror_free::tests` (`the_free_note_states_the_disk_result_and_the_local_cache`, `human_bytes_scales_to_the_unit_that_reads_best`).
- **SYNC-024 (MUST).** SYNC-018 holds for an owned v2 Space too: a freed path stays freed across heads, also when it is freed during a pass, until it is restored from the held snapshot; a restore never replaces a local file at the path. SYNC-017's retained store copy applies to v1 Spaces only; for an owned v2 Space, serving off releases the store copy after a verified destination write (SYNC-023), so a restore may fetch again. Bound tests: `serving_off_releases_the_store_copy_after_verified_write`, `a_freed_v2_path_stays_freed_until_restored`, `a_path_freed_during_a_pass_stays_freed`, `restoring_a_v2_path_refuses_to_overwrite_a_local_file`. <!-- invariant: SYNC-024 -->

## § Zero-Byte File Handling

<!-- Informed by: spdd/analysis/01-content-sharing-design.md, [User-story-8] -->

iroh-blobs rejects truly empty blobs. The watcher stores a 1-byte null sentinel (`\x00`) in the `file:` doc key instead. The companion `meta:file:` entry carries the truthful file size. The reader writes an empty file when the meta size is 0.

## § Manifest Log

<!-- Informed by: spdd/prompt/GH-451-202612140115-[Canvas]-rung-4-manifest-log-and-key-service.md -->

**SYNC-020 (MUST).** The owner's node signs one head per change of an owned v2 Space; a holder accepts the highest valid `(term, seq)` and halts a Space's sync on equivocation. Bound tests: `holder_accepts_the_highest_term_then_seq`, `equivocating_heads_halt_the_space`. <!-- invariant: SYNC-020 -->

**SYNC-021 (MUST).** History retention: every head and every page set reachable from a retained head are kept by the sequencer until an owner compaction or purge; nothing expires automatically. Bound tests: `compaction_keeps_every_head_and_drops_old_page_sets`, `tombstone_keeps_the_removed_version_reference`. <!-- invariant: SYNC-021 -->

**SYNC-022 (MUST).** A v2 holder reconciles from the decrypted snapshot diff, through the same reconciler and apply step as a v1 mirror: the selection (SYNC-012, SYNC-015) and the name policy (DOC-KEY-008 to DOC-KEY-011) apply to decrypted paths, and a changed selection file re-plans the held head. A local-only file in the way of a selected path is refused before the content is fetched. The sync status names the sampled peers and their `(term, seq)`. Bound tests: `v2_reconciler_input_is_the_decrypted_diff`, `the_selection_narrows_what_a_v2_holder_fetches`, `a_blocked_v2_path_is_refused_before_its_content_is_fetched`, `v2_paths_go_through_the_name_policy_and_the_name_map`, `sync_status_reports_sampled_heads`. <!-- invariant: SYNC-022 -->

**SYNC-025 (MUST).** A v2 holder drops the mirror row of a removed path only once the file is gone. A refused removal is reported as a path failure and a `filesystem_apply_error` conflict, and is retried on the next pass. <!-- invariant: SYNC-025 -->

- Bound tests: `packages/backend/tests/space_v2.rs::a_refused_removal_is_reported_and_retried`, `packages/backend/tests/space_v2.rs::removing_a_path_the_user_replaced_leaves_the_replacement`.

**SYNC-026 (MUST).** A v2 pass claims the mirror row before it writes a new file, and gives the claim back when the write fails. A pass interrupted at any point therefore never leaves a file the next pass would take for a local-only one. <!-- invariant: SYNC-026 -->

- Bound test: `packages/backend/tests/space_v2.rs::an_interrupted_pass_leaves_no_file_behind_as_local_only`.

## § Serving Toggle and Store Copies

<!-- Informed by: spdd/prompt/GH-451-202612140115-[Canvas]-rung-4-manifest-log-and-key-service.md -->

**SYNC-023 (MUST).** A v2 file hash is a content reference, not a GC root; with serving off the store copy is released after a verified destination write, and with serving on the store copy is kept and served. Bound tests: `serving_off_releases_the_store_copy_after_verified_write`, `serving_on_keeps_and_serves_the_store_copy`. <!-- invariant: SYNC-023 -->

## § Sync Progress Reporting

<!-- Informed by: [User-story-12], [User-story-401] -->

`GET /api/shareSyncProgress?shareId=X` reports:

- `phase`: current sync phase
- `processedItems` / `totalItems`: progress counters
- `updatedAt`: timestamp of last progress update
- `message`: human-readable status
- `isError`: whether the sync is in an error state

Returns 404 if no sync progress exists for the given share.

- **SYNC-014 (MUST).** A share's progress snapshot and event-throttle state are released when its sync stops, so the in-memory progress state is bounded by the shares syncing now rather than by every share the process has ever synced. Stopping a share's sync — including removing the share, and including a read-only source root that never ran a sync task and only published a static `Completed` snapshot — leaves no snapshot for it: `GET /api/shareSyncProgress` answers 404 and both `/api/peers` and `/api/sharePeers` report `SyncState::Idle` for that share. A share that starts syncing again repopulates its snapshot. <!-- invariant: SYNC-014 -->
  - Bound test: `packages/backend/tests/memory_budget.rs::memory_budget_read_sync_progress_released_on_stop`.

## § Watcher Restoration on Startup

<!-- Informed by: [User-story-5], [User-story-11] -->

On application startup:

- All Write-capable Spaces with persisted root paths get their watchers restored
- All Read-capable Spaces with persisted mirror roots get background read-sync restarted
- Live doc sync is re-registered for every locally known Space, so incoming sync requests for shares created or joined before the restart are accepted again
- Every joined Space runs a sync supervisor: while it has no live gossip neighbor (the owner restarted and its address changed), it re-runs `start_sync` with the stored ticket's peers on a bounded backoff (5 s doubling to 60 s, each wait drawn by ±`JITTER_RATIO` — SYNC-019), resolving their node ids through address lookup. Each re-dial is a set-reconciliation sync, so entries written on the owner while the Space was disconnected replicate as well. Liveness is read as state, not as an event: the supervisor polls whether any ticket peer holds a live gossip connection, because `NeighborUp`/`NeighborDown` are edges that are never replayed and a supervisor that attaches after the join's own edge would treat a connected Space as neighbourless and re-dial it for its whole life. The re-dial backoff resets on the transition into a connected state, so a Space that keeps failing to reach its peer backs off to the 60 s cap instead of dialing every few seconds. A round that reports no finished exchange within 15 s rebuilds the session with `leave` + `start_sync` (bounded 15 s doubling to 300 s): the engine keeps session state per `(Space, peer)` in memory and drops every later `start_sync` for a pair whose round never finished, so the rebuild is the per-Space equivalent of a restart — `joiner_restart.rs` `owner_restart_heals_live_sync_without_joiner_action`, `sync_session_recovery.rs` `stalled_sync_round_does_not_wedge_a_joined_space`, `sync_session_recovery.rs` `healthy_joined_space_stops_redialing_and_redials_after_the_owner_leaves`
- **SYNC-019 (MUST).** The sync supervisor's re-dial and rebuild waits draw a per-attempt random offset. The ladder stays deterministic — re-dial 5 s doubling to 60 s, rebuild 15 s doubling to 300 s — and every wait taken is the ladder value ± `JITTER_RATIO` (0.1), floored at the ladder's first interval, so joiners that lost an owner in the same instant do not re-dial in one burst. The caps apply to the ladder, so a wait may reach `cap · (1 + JITTER_RATIO)`. The reset transitions are unchanged: a live gossip neighbour returns the re-dial to its first interval, and `SyncFinished` returns the rebuild to its. Enforcing tests: `backoff::tests` (`a_jittered_delay_stays_inside_the_ratio_band`, `a_jittered_delay_never_goes_below_its_floor`), `services::join_service::tests` (`the_redial_wait_stays_inside_the_jitter_band`, `the_rebuild_wait_stays_inside_the_jitter_band`, `joiners_losing_the_owner_together_do_not_wait_the_same`). The supervisor's behaviour around the waits is unchanged, which `packages/backend/tests/joiner_restart.rs` and `packages/backend/tests/sync_session_recovery.rs` keep proving. <!-- invariant: SYNC-019 -->
- **SYNC-001 (MUST).** Sync resumes after an application restart without manual intervention <!-- invariant: SYNC-001 -->

## § Conflict Recording

<!-- Informed by: [User-story-16] -->

When the reconciler encounters a conflict during sync (e.g., a local file blocks an incoming shared path, or a filesystem write fails), a conflict is recorded in the `sync_conflicts` table.

### Conflict Kinds

| Kind                           | Description                                                                                                                   |
| ------------------------------ | ----------------------------------------------------------------------------------------------------------------------------- |
| `incoming_shared_path_blocked` | An incoming shared path is blocked: a local untracked file exists at the path, or the remote path is not a safe relative path |
| `filesystem_apply_error`       | A filesystem operation (create/update/delete/rename) failed                                                                   |

### Conflict Lifecycle

- Conflicts are created or updated (upserted) when detected during sync
- Conflicts are cleared when the underlying cause is resolved (e.g., local file removed)
- Only `active = 1` conflicts are visible via the API

### API

`GET /api/shareConflicts?shareId=X` returns an array of active conflicts for a share:

- `shareId`: which share the conflict belongs to
- `relativePath`: file path within the share
- `kind`: conflict type (see table above)
- `details`: human-readable description of the conflict
- `createdAt`: when the conflict was first recorded (RFC 3339)
- `updatedAt`: when the conflict row last changed (RFC 3339)

## § Bulk Conflict Resolution

<!-- Informed by: [User-story-108] -->

- **CONF-001 (MUST).** `POST /api/conflicts/resolve-all` with `{shareId, strategy}` applies the single-conflict resolution to every active conflict of the share in one run: each conflict either resolves or is counted as failed without aborting the run, the response reports `resolvedCount` and `failedCount`, and a conflict that failed stays active. <!-- invariant: CONF-001 -->
  - Bound test: `packages/backend/tests/api_conflicts.rs::resolve_all_conflicts_reports_failed_count`.

The `strategy` values are the single-conflict `ConflictResolveStrategy` spellings (`keep_local`, `keep_remote`, `keep_both`). A run over a share with no active conflicts answers `200` with `0`/`0` and the message `no active conflicts` (UNBOUND — no test covers the empty case).

## § Content Provider Registry

<!-- Informed by: [User-story-14] Stage 3 -->

The `ContentProviderRegistry` tracks which peers are known to have which content hashes for each Space. It is an in-memory data structure rebuilt from sync state on each sync cycle — no persistence required.

### Population

During `sync_read_mirror_once()`, after fetching the manifest from the remote document, all peers with grants for the space are registered as providers for the manifest's content hashes. This uses `projected_peer_grants_for_share()` to identify granted peers.

### Data Model

- Key: `(space_id, content_hash)` → Set of NodeIds
- Rebuilt on each sync cycle (not persisted)
- Thread-safe via `Arc<RwLock<...>>`

### Queries

- `providers_for(space_id, hash)` → all known providers (unfiltered)
- `stats_for_space(space_id)` → `ProviderStats { total_hashes, total_provider_entries, unique_providers }`
- `all_stats()` → stats for all spaces

### Observability Endpoint

`GET /api/contentProviders?spaceId=X` returns provider statistics:

- If `spaceId` is provided: stats for that single space
- If omitted: stats for all spaces

This endpoint is observability-only — it does not trigger any download behavior.

## § Multi-Source Download

<!-- Informed by: [User-story-18], [User-story-108], [User-story-70], [User-story-55] -->

Content fetch (`sync::multi_source_download::stage_blob_multi_source`) takes a blob from any provider registered in § "Content Provider Registry", trust-filtered per the directional trust model (`specs/authorization.md` § "Directional Trust Model"):

- **FETCH-001 (MUST).** A remote provider is eligible for a blob fetch only when that provider has granted this node `can_sync_from` for the space; providers with no trust state or without `can_sync_from` are excluded, and an all-excluded provider set fails the fetch with `no trusted providers` instead of contacting anyone. Enforcing tests: `packages/backend/tests/multi_source_download.rs` (`untrusted_providers_are_filtered_out`, `providers_without_trust_state_are_excluded`, `trusted_provider_passes_filter`). <!-- invariant: FETCH-001 -->
- **FETCH-002 (MUST).** The local blob store is consulted first and a local hit returns the content with no network access; with no provider registered for the blob the fetch fails with `no providers known`. Enforcing tests: `packages/backend/tests/multi_source_download.rs` (`local_store_hit_skips_providers`, `no_providers_returns_error`). <!-- invariant: FETCH-002 -->

A fetch names the content hash the Space's manifest carries, and the bytes are verified against it before the store admits them: a provider that answers with different bytes fails that attempt like any other transfer failure, and content that does not hash to the name the owner published never becomes a file. A provider can withhold; it cannot substitute.

Concurrency: the downloader's connection pool is bounded with a default of 3 (`config_max_concurrent_downloads_defaults_to_3`) and per-attempt outcomes are recorded in the download stats (`download_stats_recording`) — both UNBOUND to a rule ID (config and telemetry, no contract claim).

Read-sync owns blob content on joined spaces: the replica stages only metadata and read-sync fetches file content through the registry-backed downloader.

- **SYNC-002.** A joined replica carries the download policy `NothingExcept([Prefix("meta:")])`, set on import before live sync starts (`join_service::joined_space_policy`), so the iroh-docs downloader stages `meta:` entries and never file content. Read-sync fetches each file blob through `stage_blob_multi_source`, and the provider that served it is credited in `DownloadStatsTracker`. Bound tests: `redeemed_space_carries_the_joined_space_policy`, `joined_space_policy_stages_metadata_but_not_file_content`, `third_peer_downloads_from_two_registered_providers`. <!-- invariant: SYNC-002 -->
- **SYNC-003.** When the local store lacks the blob, `stage_blob_multi_source` fetches it from the providers `RegistryDiscovery` offers — only providers registered for the space that granted `can_sync_from`, repopulated from the share's projected grants on every cycle. Providers are tried one at a time over the node's blob connection pool, a failed provider hands over to the next, and the pool is bounded by `MAX_CONCURRENT_DOWNLOADS` (default 3). Bound tests: `discovery_yields_only_providers_that_granted_sync_from`, `discovery_yields_nothing_when_no_provider_is_trusted`, `fetch_attributes_success_to_the_serving_provider`, `two_providers_one_consumer_downloads_real_bytes`, `failover_when_one_provider_is_down`, `untrusted_provider_skipped_trusted_provider_succeeds`. <!-- invariant: SYNC-003 -->
- **SYNC-004.** A provider that departs before or during the transfer fails its attempt; a surviving provider serves the whole blob and the mirror file is only materialized complete, never as a partial file. Bound test: `download_completes_from_surviving_provider_after_the_publisher_departs`. <!-- invariant: SYNC-004 -->
- **SYNC-005.** A fetch is whole-blob: one provider serves a given request and retrieval is never split across providers or chunks. **Not met:** chunked multi-source serving. A raw blob is always requested whole from a single provider and there is no per-provider chunk progress. <!-- invariant: SYNC-005 -->
- **SYNC-006 (MUST).** A provider attempt that fails is reported with the provider's id and the class of its failure — `connect-timeout`, `connect`, `denied`, `rate-limited`, `provider-error` or `transfer` — and the fetch error names every provider that was tried. The failure class is never collapsed into a bare "unable to download". The provider dial is bounded by `PROVIDER_CONNECT_TIMEOUT_MS` (default 30 s), which a relay-only path fits, and the whole fetch by `CONTENT_FETCH_TIMEOUT_SECS` (default 600 s). Bound tests: `a_denied_fetch_names_the_provider_and_the_failure_class`, `an_unreachable_provider_is_reported_as_a_connect_failure`, `a_slow_dial_is_reported_as_a_connect_timeout`, `the_provider_connect_timeout_is_configurable`. <!-- invariant: SYNC-006 -->
- **SYNC-007 (MUST).** A blob crosses a relay-only path: two endpoints with no IP transport between them fetch through a relay server. Bound test: `a_blob_crosses_a_relay_only_path`. <!-- invariant: SYNC-007 -->
- **SYNC-008 (MUST).** A cycle that cannot fetch every planned blob applies the ones it could and leaves the share in `phase: error` with `isError: true`, naming the missing count and the first cause; the next cycle's phase resets do not overwrite that error, and a cycle that reaches real progress clears it. Bound tests: `a_failed_cycle_stays_visible_across_retries`, `a_cycle_that_cannot_fetch_a_blob_records_it_and_keeps_the_rest`. <!-- invariant: SYNC-008 -->
- **SYNC-009 (MUST).** Per-provider retry state is bounded. A provider that fails `PROVIDER_FAILURE_THRESHOLD` (default 3) consecutive attempts is parked for a cooldown that starts at 30 s and doubles to 600 s, and every park sets its deadline at the cooldown plus a draw in `[0, cooldown · JITTER_RATIO]` — the doubling table stays deterministic and only the deadline carries the draw, so nodes that failed against one provider do not unpark it in the same instant; the 600 s cap applies to the table, so a deadline may reach `600 s · (1 + JITTER_RATIO)`; a success drops its entry; the ledger tracks at most 64 providers, evicting the entry whose last failure is oldest at the cap. A throttled answer (`rate-limited`, `ERR_LIMIT`) is a statement about the request, not the peer: it adds no consecutive failure and does not extend a park already in effect, so repeated throttling never doubles the cooldown, while the download stats count it as `throttles` beside `failures` so a throttled provider stays distinguishable from a broken one. A fetch whose every trusted provider is parked fails without dialling anyone, naming the cooldown. Bound tests: `memory_budget_c5_unreachable_peers_stay_bounded`, `a_provider_is_parked_after_the_threshold`, `the_ledger_never_tracks_more_than_the_cap`, `the_cooldown_is_capped`, `a_rate_limited_answer_leaves_the_retry_ledger_unchanged`, `failure_classes_keep_their_retry_consequence`. <!-- invariant: SYNC-009 -->
- **SYNC-010 (MUST).** A fetched blob is never held in RAM on the share path: the apply phase streams its bytes out of the local blob store into the destination's temporary file, so no copy of the file is materialized between the store and the mirror and a cycle writes each byte twice. The apply batch is flushed when its destination bytes reach `APPLY_BATCH_BYTE_BUDGET_MIB` (default 256 MiB) as well as when the plan ends. Peak resident growth is flat in blob size. Bound tests: `memory_budget_c4_blob_fetch_growth_is_flat_in_blob_size`, `a_cycle_writes_each_byte_twice`, `a_blob_source_streams_the_stored_bytes_from_a_blocking_thread`. <!-- invariant: SYNC-010 -->
