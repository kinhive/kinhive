## 2026-11-12 — fix(backend): detect same-size .kinhiveignore rewrites within one mtime tick

- Scope: `packages/backend/src/fs/ignore_patterns.rs`
- Why lightweight: root-cause bugfix in `IgnoreMatcher::refresh` where `(mtime, len)` stamp skipped same-size `.kinhiveignore` rewrites occurring within a single kernel `mtime` tick (~4 ms on ext4), causing missed rule updates (`WATCH-002`) and intermittent failures in `refresh_picks_up_rule_changes`
- Risk check: internal change-detection cache inside `IgnoreMatcher` using `iroh_blobs::Hash::new` (BLAKE3); no external API, Cargo dependency, or schema changes
- Follow-up: none
