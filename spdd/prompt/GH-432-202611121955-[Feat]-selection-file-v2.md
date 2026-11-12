# Prompt: Selection file v2 — inclusion-list format

## Context

Read `spdd/analysis/GH-309-202611121330-[Analysis]-selective-sync.md` first: it records the v1
format and the projection shape this change builds on.

Story: GH-432. Parent: #309. This branch stacks on `main` @ `23c4ea2`.

## What to build

1. **`packages/backend/src/fs/selection.rs`** — the selection moves out of `ignore_patterns.rs`
   into its own module. `SELECT_FILE_NAME`, `SELECT_FORMAT_MARKER`, `SelectionFormat`,
   `SelectionRules` (v1 exclusion and v2 inclusion behind one `parse`/`selects` surface),
   `SelectionParseError`, `SelectionMatcher`. v2 matching is most-specific-rule-wins with no
   subtree pruning; v1 delegates to `IgnoreRules` unchanged.

2. **`packages/backend/src/fs/ignore_patterns.rs`** — expose `Atom`, `Segment`, `segments_match`,
   `compile_segments` and `strip_trailing_spaces` to the sibling module; keep `Rule` carrying its
   raw text and add `patterns()` / `pattern_excludes()` for reporting. The ignore grammar itself
   does not change.

3. **`packages/backend/src/handlers/selection.rs`** — `GET` and `PUT /api/shares/{id}/selection`,
   the v1→v2 conversion, and the plan-effect delta. Writes go through `SafeRoot::write_atomic`.

4. **`packages/backend/src/api_types.rs`, `routes.rs`** — the four selection records, the two
   routes, and the OpenAPI registration; regenerate the generated pair and `openapi.zod.mts`.

5. **`packages/backend/tests/selective_sync.rs`** — four integration tests proving the folder rule
   picks up later files, the file rule does not, a negation carves a subtree, and an unparseable
   file downloads nothing.

6. **`packages/backend/tests/selection_api.rs`** — the round trip, the rejected write, the
   conversion and the 404 for a Space with no mirror root.

7. **Specs** — `specs/sync-reconciliation.md` SYNC-015 and SYNC-016, SYNC-012 scoped to v1;
   `specs/watcher-behavior.md` WATCH-010 rewritten for the two grammars.

8. **Docs** — `docs/12-joiner-quickstart.md` and its `.pl.md` sibling: the inclusion list first,
   the exclusion list as the original format, and the one-line way to mirror a single folder.

## Constraints

- No existing selection file changes meaning: a file without the marker keeps v1 semantics.
- An unparseable file selects nothing; it never falls back to downloading the whole Space.
- `.kinhiveignore` keeps gitignore subtree pruning; the asymmetry is deliberate and stated.
- The file stays the source of truth; the API derives its answer from the text it wrote.
- English in code, comments, commits and the PR body; comments state the present, never history.
- `cargo fmt --check`, `clippy --all-targets -D warnings`, `pnpm test:backend`,
  `pnpm check:openapi:generated` and `pnpm check:spec-links` must pass.
