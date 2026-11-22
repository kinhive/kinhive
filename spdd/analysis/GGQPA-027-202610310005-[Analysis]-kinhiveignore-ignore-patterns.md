# GGQPA-027 — [Analysis] Per-share `.kinhiveignore` (Story 109, variant 3)

<!-- prettier-ignore -->
Date: 2026-10-31
Story: [User Story 109](../../requirements/%5BUser-story-109%5Dwatcher-ignore-patterns-decision.md)

## Decision

The owner picked variant 3 (per-share `.kinhiveignore`, gitignore syntax) — review comment `3` on [PR #105](https://github.com/baterja/kinhive/pull/105) on 2026-10-30. The three-variant comparison lives on the story card (§ Design) and is not repeated here.

## Mechanism

- The Night 3 conformance audit (F-14) found `specs/watcher-behavior.md` § Ignore Patterns promising exclusions no code performed; variant 3 replaces the promise with an opt-in per-Space ignore file instead of deleting the section or hard-coding a junk list.
- `fs::ignore_patterns` compiles gitignore syntax into segment rules (basename vs anchored, `**`, `?`, `[...]`, `!` negation with last-match-wins, trailing-`/` directory-only, subtree exclusion).
- All publication derives its share-relative key through one chokepoint, `fs::watcher::normalize_relative_path_with_names`; it consults the matcher first, so event ingest, full scans and polling scans skip excluded paths and never write them to the document or `mirror_state`.
- Editing `.kinhiveignore` re-baselines the document: the event-driven watcher re-runs a full scan (tombstoning newly excluded files, ingesting newly included ones); the polling fallback drops its directory cache when the rules change.

## Compatibility

- No `.kinhiveignore` means empty rules: every file under the root syncs exactly as before (apart from the DOC-KEY-012 reserved local-only names).
- The root `.kinhiveignore` is local policy and never published (WATCH-003); nested files with the same name are ordinary files.

## Accepted consequence

- Exclusion is per node root, not per Space record: collaborators cannot push ignore policy onto each other — a downloaded nested `.kinhiveignore` is just a file.
- A directory exclusion cannot be re-included below it (`!` cannot resurrect a file under an excluded directory) — gitignore semantics, spelled out in WATCH-001.
