## 2026-11-09 — docs(comments): shorten the largest comment blocks

- Scope: `packages/backend/src/reconciler.rs`, `packages/backend/src/fs/watcher.rs`, `packages/backend/src/fs/watcher_config.rs`, `packages/backend/src/sync/name_policy.rs`, `packages/backend/src/sync/apply.rs`, `packages/backend/src/sync/safe_root.rs`, `packages/backend/src/sync/mod.rs`, `packages/backend/src/services/share_service.rs`, `packages/web/src/client/components/ShareDetails.tsrx`.
- Why lightweight: comment-only pass from the Opus 2 review. No executable statement, signature, behaviour, API or schema change; only module/function docs and one component contract.
- Risk check: `cargo fmt --check` and `cargo check -p kinhive-backend` pass. The touched Rust files only change doc comments; the TSRX file only gains a comment block.
- Follow-up: none.
