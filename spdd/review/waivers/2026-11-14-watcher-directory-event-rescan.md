## 2026-11-14 — fix(watcher): re-baseline the Space on a directory event

- Scope: `packages/backend/src/fs/notify_adapter.rs` (`FileChange::is_dir`, decided by stat'ing the
  path at flush time), `packages/backend/src/fs/watcher.rs` (a directory event runs `full_scan`
  instead of ingesting one path), `packages/backend/tests/api_shares.rs`
  (`a_directory_moved_in_with_contents_is_published`), `tests/e2e/test_search_ui.helpers.ts`
  (`waitForPublishedPath`), `tests/e2e/test_search_ui.spec.ts` and
  `tests/e2e/test_search_ui.compose.spec.ts` (the fixed `sleep(3_500)` replaced with a wait for the
  manifest row), `specs/watcher-behavior.md` (WATCH-011), this entry.
- Why lightweight: root-cause bugfix with a measured transcript — the e2e test failed on `main`
  ([run 43556491744](https://github.com/kinhive/kinhive/actions/runs/43556491744)) waiting 45 s for
  a file the owner never published. No API, data format or authorization semantics change; the
  watcher keeps its existing contract and gains the subtree case it was silently dropping.
- Risk check: the fix is scoped to the notify path's event loop and adds no new state. `is_dir` is
  read from the filesystem when the debounce window closes, so it is correct for a rename (which
  carries no "folder" kind) and `false` for a path that no longer exists. A directory event now
  costs one `full_scan` of the Space instead of one `ingest_single_path`; that is the same work the
  ignore-file branch already does, and a scan is what makes the subtree visible. Verified:
  `a_directory_moved_in_with_contents_is_published` fails on `main` (`condition not met within 10s`)
  and passes with the fix; `api_shares`, `notify_latency`, `polling_alias_scan`, `read_only_source`,
  `api_share_removal`, `mirror_reconciliation` — 38/38 pass; `cargo clippy --all-targets -D warnings`
  clean; `cargo fmt --check` and `prettier --check` clean; `eslint tests/e2e/` clean.
- Follow-up: the polling fallback already converges on the same shape (`incremental_scan` re-reads a
  directory whose mtime changed), so no change was needed there. A directory event still costs a
  full tree walk; if a Space with a very large tree ever shows up in a profile, the next step is a
  subtree-scoped scan rather than the whole root.
