# GGQPA-027 — [Feat] Per-share `.kinhiveignore` (Story 109, variant 3)

<!-- prettier-ignore -->
Date: 2026-10-31
State: implemented
Story: [User Story 109](../../requirements/%5BUser-story-109%5Dwatcher-ignore-patterns-decision.md)
Analysis: [GGQPA-027 analysis](../analysis/GGQPA-027-202610310005-%5BAnalysis%5D-kinhiveignore-ignore-patterns.md)

## R — Requirements

A share root may carry a `.kinhiveignore` file (gitignore syntax); everything the node publishes from that root is filtered through it, rule changes re-baseline the document, and the root ignore file itself is never published. Without the file, sync behavior is unchanged.

## E — Entities

`IgnoreRules`, `Rule`, `Segment`, `Atom`, `IgnoreMatcher` (`fs::ignore_patterns`); the publish-key chokepoint `normalize_relative_path_with_names` (`fs::watcher`).

## A — Approach

Variant 3 (owner's pick): compile gitignore syntax into segment rules and consult one file-backed matcher at the shared path-normalization chokepoint, so every publish path (event ingest, full scan, polling scan) is filtered identically.

## S — Structure

- `packages/backend/src/fs/ignore_patterns.rs` — parser, matcher, unit tests (WATCH-001, WATCH-003).
- `packages/backend/src/fs/watcher.rs` — matcher wiring through ingest/scan paths, re-baseline on ignore-file change, publish-key test (WATCH-002).
- `specs/watcher-behavior.md` — § Ignore Patterns rewritten to the shipped behavior.
- `requirements/[User-story-109]watcher-ignore-patterns-decision.md` — decision recorded.

## O — Operations

1. RED: `fs::watcher::tests::excluded_paths_yield_no_publish_key` fails without the chokepoint check; `fs::ignore_patterns::tests` do not compile (module missing).
2. GREEN: parser + chokepoint wiring + re-baseline on ignore-file change.
3. Gate: fmt, clippy `--tests -D warnings`, `pnpm test:backend`, `pnpm check:spec-links`.

## N — Norms

Ignore rules govern publication only; a read-mirror root does not publish and does not consult them. Nothing is excluded by default (`.DS_Store` and hidden files sync unless a pattern excludes them) — "share anything the OS allows" stays the default.

## S — Safeguards

A missing or unreadable ignore file degrades to empty rules (everything syncs); a malformed pattern line is skipped or taken literally, never a hard error; the root `.kinhiveignore` is never published even when a pattern re-includes it (WATCH-003).
