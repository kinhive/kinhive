## 2026-11-12 — test(sync): cover the selection file's reserved-name path on a write share

- Scope: `packages/backend/src/sync/name_policy.rs` (`the_selection_file_is_reserved_at_the_root_only`), `packages/backend/src/fs/watcher.rs` (`the_selection_file_is_never_published_from_a_share_root`), `specs/sync-reconciliation.md` and `specs/watcher-behavior.md` (the two new names added to the enforcing-test lists).
- Why lightweight: test-only coverage of a rule the same branch already implements — DOC-KEY-012's reserved local-only names now include `.kinhive-select`, and the publish path consults it. No production code changes.
- Risk check: both tests pass in isolation (0.03 s); `cargo clippy --tests -D warnings`, `cargo fmt --check` and `scripts/check-spec-links.sh` are clean, so the added names cannot break the ID gate.
- Follow-up: none.
