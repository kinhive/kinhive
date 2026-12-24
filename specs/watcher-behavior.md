# Spec: Watcher Behavior

> Living specification — always reflects current expected behavior. Updated in the same PR that changes behavior.

## § Watcher Architecture

<!-- Informed by: [User-story-5], [User-story-11] -->

`WatcherManager` manages one background task per watched Space:

- Each watcher monitors a Space's root path for filesystem changes
- Watchers are keyed by `NamespaceId` (Space identity)
- Starting a watcher for an already-watched Space stops the old watcher first

## § OS-Native Watching with Polling Fallback

<!-- Informed by: [User-story-10] -->

Each watcher attempts OS-native file watching first:

1. Uses the `notify` crate for OS-level filesystem events
2. Debounces events with a 500ms window
3. If OS-native watching fails (unsupported filesystem, permission error), falls back to polling with a warning log
4. Polling uses adaptive backoff: starts at 10 seconds (`WATCHER_POLL_MIN_SECS`), backs off to 120 seconds (`WATCHER_POLL_MAX_SECS`) when idle, resets to minimum on detected changes, and draws a per-attempt jitter offset (WATCH-012) so watchers of different Spaces do not scan in the same phase
5. Polling scans are serialized — the next poll waits for the previous scan to complete

- **WATCH-004 (MUST).** A create, modify or delete on the watched root surfaces to the sync pipeline within the debounce window (`WATCHER_DEBOUNCE_TIME_MS`, default 500 ms). <!-- invariant: WATCH-004 -->
  - Bound test: `packages/backend/tests/notify_latency.rs::notify_create_modify_delete_detected_within_500ms`.
- **WATCH-005 (MUST).** The watcher timing configuration is `WATCHER_DEBOUNCE_TIME_MS` (default 500), `WATCHER_POLL_MIN_SECS` (default 10), `WATCHER_POLL_MAX_SECS` (default 120) and `WATCHER_POLL_BACKOFF_FACTOR` (default 2), and out-of-range values clamp to the nearest documented bound. Enforcing tests: `fs::watcher_config::tests` (`from_env_uses_documented_defaults`, `from_env_clamps_invalid_values`). <!-- invariant: WATCH-005 -->
- **WATCH-012 (MUST).** The polling backoff draws a per-attempt random offset. The base interval stays a deterministic function of the idle streak — `WATCHER_POLL_BACKOFF_FACTOR` growth capped at `WATCHER_POLL_MAX_SECS` — and the wait actually taken is that base ± `JITTER_RATIO` (0.1), floored at `WATCHER_POLL_MIN_SECS`; the cap applies to the base, so a draw may reach `WATCHER_POLL_MAX_SECS · (1 + JITTER_RATIO)`. Watchers of different Spaces therefore idle out of phase instead of scanning the same disk in one tick. A scan that detects a change returns to `WATCHER_POLL_MIN_SECS` exactly, with no draw, so jitter never delays the post-change scan. Enforcing tests: `backoff::tests` (`a_jittered_delay_stays_inside_the_ratio_band`, `a_jittered_delay_never_goes_below_its_floor`, `the_cap_applies_to_the_base_so_the_ceiling_is_cap_times_the_ratio`), `fs::watcher::tests` (`a_detected_change_schedules_the_next_scan_at_the_poll_minimum`, `the_poll_backoff_stays_inside_the_jitter_band`). <!-- invariant: WATCH-012 -->

## § Change Detection

<!-- Informed by: [User-story-5] -->

On detected changes, the watcher:

1. Scans the Space's root directory recursively
2. Computes BLAKE3 content hashes for each file
3. Compares against the current iroh document state
4. Writes new or changed entries to the iroh document
5. Records tombstones for deleted files

- **WATCH-011 (MUST).** A directory event re-reads the tree instead of acting on the named path alone. The OS event stream describes a directory as one event and says nothing about the files already inside it — `notify` emits the directory's own `CREATE`/rename and installs the watch for a new directory only afterwards, without enumerating what is already there. A file written into that window, or a populated directory moved in whole, therefore produces no event at all, and reacting to the named path alone leaves its contents unpublished until a restart. The watcher must treat any event whose path is a directory as a signal to re-baseline the Space; it decides "is a directory" by stat'ing the path when the debounce window closes, never from the event kind, because a directory moved into the tree arrives as a rename. <!-- invariant: WATCH-011 -->
  - Bound test: `packages/backend/tests/api_shares.rs::a_directory_moved_in_with_contents_is_published`.

## § Ignore Patterns

<!-- Informed by: [User-story-10], [User-story-109] -->

Per-Space policy: a share root may carry a `.kinhiveignore` file in gitignore syntax, and everything a node publishes from that root is checked against its rules first. Nothing is excluded by default — system files (`.DS_Store`, `Thumbs.db`) and hidden files sync unless a pattern excludes them. Ignore rules govern publication only; a read-mirror root does not publish and does not consult them. The read mirror has its own file, `.kinhive-select`, which governs download selection instead of publication (`specs/sync-reconciliation.md` § "Selective Sync"): the two names are distinct so one word never carries two meanings depending on capability.

- **WATCH-001 (MUST).** `.kinhiveignore` follows gitignore syntax: blank lines and `#` comment lines are skipped, trailing spaces are stripped (a `\` escapes one), `!` negates and the last matching pattern wins, a trailing `/` restricts a pattern to directories, a leading or interior slash anchors the pattern to the share root, `**` spans directories, `?` matches within one segment, and `[...]` is a character class. Exclusion of a directory excludes its whole subtree — a negation cannot re-include a file below an excluded directory. Enforcing tests: `fs::ignore_patterns::tests` (`gitignore_syntax_is_honored`, `negation_re_includes_until_the_last_match`, `excluded_directories_prune_their_subtree`). <!-- invariant: WATCH-001 -->
- **WATCH-002 (MUST).** Every published path derives its share-relative key through the shared path normalization (`fs::watcher::normalize_relative_path_with_names`), which consults the ignore rules first: an excluded path yields no key and never reaches the document or `mirror_state` (event ingest, full scans and polling scans alike). A change to `.kinhiveignore` re-baselines the document — newly excluded files are tombstoned, newly included files are ingested. Enforcing tests: `fs::watcher::tests` (`excluded_paths_yield_no_publish_key`), `fs::ignore_patterns::tests` (`refresh_picks_up_rule_changes`, `refresh_detects_same_size_rewrite_within_single_mtime_tick`). <!-- invariant: WATCH-002 -->
- **WATCH-003 (MUST).** The root `.kinhiveignore` is local policy and never published; nested files with the same name are ordinary files. Enforcing tests: `fs::ignore_patterns::tests` (`ignore_file_itself_is_never_published`). <!-- invariant: WATCH-003 -->
- **WATCH-010 (MUST).** `.kinhive-select` is local policy at the read-mirror root: it selects what the node downloads and is never published or mirrored. It is an inclusion list (`specs/sync-reconciliation.md` SYNC-015). A write-capable share that carries one does not publish it either — it is a reserved local-only name at the share root (DOC-KEY-012) — while a nested file with the same name is an ordinary file. Enforcing tests: `fs::selection::tests` (`a_folder_rule_is_recursive_and_a_file_rule_is_exact`, `the_selection_file_is_never_selected`, `refresh_detects_a_same_size_rewrite_within_one_mtime_tick`), `packages/backend/tests/selective_sync.rs` (`the_selection_file_is_never_published`), `fs::watcher::tests` (`the_selection_file_is_never_published_from_a_share_root`). <!-- invariant: WATCH-010 -->
- The reserved local-only names of DOC-KEY-012 (`specs/sync-reconciliation.md`) are skipped independently of the ignore rules.

## § Watcher Lifecycle

<!-- Informed by: [User-story-5], [User-story-11] -->

- **Start**: when a Write-capable Space is created or joined with a root path
- **Stop**: when a Space is removed
- **Restore**: on application startup, all Write-capable Spaces with persisted root paths get watchers restored

- **WATCH-006 (MUST).** Removing a Space stops its watcher and the removal completes cleanly while the watcher is active. Enforcing test: `packages/backend/tests/api_share_removal.rs::remove_share_with_active_watcher_handles_gracefully`. The Start and Restore bullets are UNBOUND (no test asserts the creation-time start or the startup restore). <!-- invariant: WATCH-006 -->

## § Owned Spaces (v2)

<!-- Informed by: spdd/prompt/GH-451-202612140115-[Canvas]-rung-4-manifest-log-and-key-service.md -->

An owned v2 Space has no document to write into, so its watcher publishes whole snapshots: it uses the same event source, debounce and polling fallback as above, and every wake-up scans the root and hands the result to the sequencer, which signs at most one head (SYNC-020). A file is read again only when its length or modification time moved since the head that named it.

- **WATCH-013 (MUST).** Every change under the root of an owned v2 Space reaches a signed head without a restart, and changes made while the node was down reach one after it starts. The publish rules are those of § "Ignore Patterns" and the reserved local-only names of DOC-KEY-012. A scan that finds nothing new signs nothing. <!-- invariant: WATCH-013 -->
  - Bound test: `packages/backend/tests/space_v2.rs::a_change_under_an_owned_v2_root_signs_a_head`.
  - Bound test: `packages/backend/tests/space_v2.rs::an_owned_v2_root_publishes_through_the_ignore_and_reserved_name_rules`.
  - Bound test: `packages/backend/tests/space_v2.rs::an_owned_v2_watcher_resumes_after_restart`.
- **WATCH-014 (MUST).** An empty root publishes deletions only when it is the directory the running watcher has already seen with content; otherwise — an unmounted disk, a replaced directory — the pass fails, publishes nothing and is retried. A missing root is never created by the watcher. <!-- invariant: WATCH-014 -->
  - Bound test: `packages/backend/tests/space_v2.rs::an_emptied_mount_point_publishes_no_deletions`.
  - Bound test: `packages/backend/tests/space_v2.rs::deleting_the_last_file_of_a_watched_root_is_published`.
- **WATCH-015 (MUST).** A file or directory the watcher cannot read keeps its published entries and does not hold back the rest of the snapshot; the watcher rescans on the polling backoff until it can read it. <!-- invariant: WATCH-015 -->
  - Bound test: `packages/backend/tests/space_v2.rs::an_unreadable_path_keeps_its_published_entry`.

Hashing and sealing run before the head-signing lock is taken, so a revocation never waits for a large file.

## § Mount Validation

<!-- Informed by: docs/05-project-structure-and-guidelines.md, specs/ui-components.md -->

Before starting a watcher, the root path is validated:

- System mount points are rejected (both for share source and download target)
- Mount descriptors are loaded from the system to identify protected paths
- Path validation uses `fs::validate_root_path()` with a purpose parameter

## § Watcher Origin Tracking

<!-- Informed by: [User-story-5], [User-story-11] -->

After successfully writing file content and metadata to the iroh document, the watcher also persists the entry in `mirror_state`:

- **File ingest**: After `doc.set_bytes()` succeeds, the watcher queries the entry back from the document to obtain the exact content hash and timestamp, then calls `mirror_state.upsert_entry()` with `PathKind::Mirrored`.
- **File removal**: After `doc.del()` succeeds, the watcher calls `mirror_state.delete_entry()`.
- This prevents the read-sync reconciler from redundantly re-downloading files that the watcher itself just pushed.
- The watcher and read-sync share the same `MirrorStateStore` instance via `Arc`.

### Initial Scan Gate

`WatcherManager::start_watcher()` returns a readiness handle for the initial baseline scan:

- OS-native watchers signal readiness after the startup `full_scan()` completes.
- Polling fallback watchers signal readiness after the first `incremental_scan()` completes.
- Starting an already-active watcher returns an already-ready handle.

Write-capable Spaces with local roots await this readiness before read-sync is started. That guarantees `mirror_state` is populated with files that already exist locally before the first read-sync reconciliation pass considers remote document entries.

**WATCH-007 (MUST).** Creating a Space with a root path waits for the watcher's initial baseline scan before the create request returns, so `mirror_state` holds the pre-existing local files before the first read-sync pass. Enforcing test: `packages/backend/tests/api_shares.rs::share_create_waits_for_watcher_initial_scan_before_returning`. The polling-fallback readiness half (first `incremental_scan()`) is UNBOUND. <!-- invariant: WATCH-007 -->

## § Read-Only Source Roots

<!-- Informed by: [User-story-76] -->

A Space root this node publishes from and cannot write to — a read-only mount, or a directory without write permission — is a **source only**: the watcher publishes its content into the document and the Space serves as a publisher, and remote content is never materialized back into the root. Owned shares (`shareCreate`) and write-capable joins (`shareJoin`) both run this path through `start_bidirectional_sync`; a writable root there stays bidirectional (watcher plus read-mirror). A read join is a mirror, never a source, and is covered below.

`fs::validate_root_path` accepts a read-only mount for `RootPathPurpose::ShareSource` and still rejects it for `RootPathPurpose::DownloadTarget`. `fs::is_writable_root` answers the runtime question with one `access(2)` call, which reports `EROFS` on a read-only mount and `EACCES` without write permission.

- **WATCH-008 (MUST).** No operation writes into a source root the process cannot write to: not the initial scan, watcher start, share creation, a join, conflict resolution, share removal or a restart. Every path that would materialize content into the root is skipped before its first mutating call, and an existing root is never passed to `create_dir_all`. <!-- invariant: WATCH-008 -->
  - Bound test: `packages/backend/tests/read_only_source.rs::read_only_source_root_is_never_written` records every open/create/mkdir/rename/unlink/chmod/xattr call of the lifecycle process through an `LD_PRELOAD` probe and asserts zero mutating calls under the source root, while the same log shows read-only opens of the source files and the joining peer's writes under its own mirror root (proof the probe was live).
- **WATCH-009 (MUST).** A Space this node owns whose root is not writable reports publishing-only mode instead of a sync error: `read_sync` holds phase `completed` with the message `Read-only source root: publishing local changes only; remote changes are not applied`, and no read-mirror loop starts for it. A conflict resolution that would write the remote version into such a root is refused with `409 Conflict` before touching the filesystem. Enforcing test: `packages/backend/tests/read_only_source.rs::read_only_source_lifecycle_under_probe`. <!-- invariant: WATCH-009 -->

The read-join case is separate. The joining node starts the read-mirror loop for its target root from the join handler and again at startup, and neither path runs the source-root writability check. On every tick `sync_read_mirror_once` reads `is_writable_root` before its first filesystem call; when the target is not writable it records phase `completed` with the message `Root is not writable by this process; remote changes are not applied` and returns without creating or modifying anything under the target. The loop keeps ticking, so a target that becomes writable is applied on the next tick. This half is UNBOUND: no test joins into an unwritable target, and `validate_root_path` rejects only a read-only _mount_ for a download target, so a directory whose permission bits deny writing reaches this state.
