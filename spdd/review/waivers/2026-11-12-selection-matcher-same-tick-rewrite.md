## 2026-11-12 — fix(backend): apply the same content-addressed freshness to the selection file

- Scope: `packages/backend/src/fs/ignore_patterns.rs`
- Why lightweight: same-class root-cause bugfix in `SelectionMatcher::refresh`, the sibling of the matcher this branch already fixes — `(mtime, len)` skipped a same-size `.kinhive-select` rewrite inside one kernel `mtime` tick, so a selection change silently failed to re-plan (`WATCH-010`, `SYNC-012`)
- Risk check: internal change-detection cache only, using the same `iroh_blobs::Hash::new` (BLAKE3) digest the branch introduced for `.kinhiveignore`; no external API, Cargo dependency, or schema changes
- Follow-up: none
