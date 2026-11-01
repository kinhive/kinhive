## 2026-10-24 — refactor(doc): extract doc-key constants into doc_keys module

- Scope: packages/backend/src/doc_keys.rs (new), packages/backend/src/lib.rs, packages/backend/src/fs/watcher.rs, packages/backend/src/services/share_service.rs
- Why lightweight: Review follow-up on PR #27 — mechanical extraction of scattered `file:` / `meta:*` doc-key literals into one module of constants and two key builders. Pure refactor: no behavior change.
- Risk check: cargo fmt/clippy clean, full backend gate green (367/367).
