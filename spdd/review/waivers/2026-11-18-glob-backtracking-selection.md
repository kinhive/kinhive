## 2026-11-18 — fix(fs,selection): bound glob matching, optimize rule_spans, and refuse selection symlinks

- Scope: `packages/backend/src/fs/ignore_patterns.rs`, `packages/backend/src/fs/selection.rs`, `packages/backend/src/handlers/selection.rs`
- Why lightweight: targeted performance and symlink-safety bugfixes with well-defined root causes preserving existing `WATCH-001`, `SYNC-015`, `SYNC-016`, and `DOC-KEY-006` behavior; no new routes, wire formats, or domain entities.
- Risk check: full REASONS canvas is unnecessary because glob matching semantics, `rule_spans` output, and HTTP API contracts remain unchanged; adversarial backtracking, differential equivalence, scale, and symlink-refusal unit/handler tests plus selection/sync integration tests cover the changes.
- Follow-up: none.
