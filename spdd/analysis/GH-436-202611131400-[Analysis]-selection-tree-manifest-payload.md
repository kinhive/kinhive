# Analysis: Selection UI — the manifest payload and the three folder states

## Status

- State: Active
- Readiness: implemented in the same change; every number below was measured on `origin/main` @
  `84c95ba` plus the uncommitted tree of this branch.
- Source: GH-436 (owner pick: option C in frame D — a manifest tree with checkboxes inside a
  surface that shows both `.kinhive-select` and `.kinhiveignore` side by side)
- Parent: GH-309. Backend dependency GH-432 shipped the selection grammar and its API.

## Business Input

The selection endpoint answers counts and rule rows, not paths. `ShareSelectionResponse`
(`packages/backend/src/api_types.rs:392`) carries `text`, `rules`, `excluded_paths`,
`selected_paths` and `error`; `manifest_paths()` (`packages/backend/src/handlers/selection.rs:54`)
unions the mirrored, available and freed rows internally and returns bare strings. A tree cannot
render a row from a bare string: it needs the path's local kind and what the effective selection
does with it.

So the story owns the payload as well as the surface. The alternative — a sibling
`GET /api/shares/{id}/manifest` — was rejected: the tree renders the selection and the manifest
together, and two calls would let the two halves disagree between round trips.

## What the grammar can say about one path

`SelectionRules::decide` walks the leaf and every ancestor through the same `(specificity, rule
index)` comparison that `selects` uses, so the answer to "is it selected" and the answer to "which
rule decided it" cannot diverge. Four states fall out, plus one for the absence of a file:

| State        | Deciding rule                     | What it means for a file published later |
| ------------ | --------------------------------- | ---------------------------------------- |
| `whole`      | a `+ folder/` naming an ancestor  | lands on disk with no action             |
| `file`       | a `+ path` naming the path itself | stays off disk                           |
| `excluded`   | a `- path` or `- folder/`         | stays off disk                           |
| `none`       | no rule matches                   | stays off disk                           |
| `unfiltered` | no file at all                    | lands on disk with no action             |

`unfiltered` is separate from `whole` because the two are reached differently: deleting the file
downloads everything, while a whole-folder tick writes one rule. The tree says which one it is.

## Sizes

`mirror_entries` has no size column (`packages/backend/src/store/mirror_state/migrations.rs`), and
GH-432's Scope Out records why the backend does not aggregate sizes from `fetch_meta_sizes`
(`packages/backend/src/services/share_service/queries.rs:49`). The meta document is the only place
the published size exists, and the handler already opens the Space document to read the selection
file's siblings — one `fetch_meta_sizes` call per request is the cost, and it is a document scan
the sync cycle already performs every cycle.

A path with no meta entry renders without a size. The tree must not invent one.

## The publish pane

There is no `.kinhiveignore` endpoint. `IGNORE_FILE_NAME`
(`packages/backend/src/fs/ignore_patterns.rs:19`) is read by `IgnoreMatcher::load` as local policy,
no handler exposes or writes it, and `IgnoreRules` has no rule-listing introspection — only
`parse` and `is_excluded`. AC7 ships the disabled pane and its reason; the rule list is its own
story.

## Linked Work Items

- GH-436 — this analysis and the change.
- GH-432 — the selection grammar and `GET`/`PUT /api/shares/{id}/selection`; closed.
- GH-326 / PR #457 — split `ShareDetails.tsrx` into a shell plus panels, which is what this change
  branches from.
- GH-406 — freeing a mirrored path from disk. The tree shows a `freed` row; it does not free one.

## Structure

- `packages/backend/src/fs/selection.rs` — `SelectionDecision` and `SelectionRules::decide`; the
  single walk `selects` now delegates to.
- `packages/backend/src/api_types.rs` — `ManifestPathRecord`, and `manifest` on
  `ShareSelectionResponse`.
- `packages/backend/src/handlers/selection.rs` — `manifest_rows` (path plus projection kind),
  `manifest_sizes` (the meta document), `manifest_records` (the five states).
- `packages/web/src/client/home/selectionTree.mts` — folds the flat rows into folder rows and
  writes the rule text a tick produces.
- `packages/web/src/client/components/SelectionTreePanel.tsrx` — the tree, the generated file and
  the parse error.
- `packages/web/src/client/components/ShareDetails.tsrx` — the two panes and the save flow.
- `specs/ui-components.md` § "Download Selection" — SELTREE-001…007.

## Constraints that decide the shape

1. **One grammar walk.** `selects` becomes `decide(...).is_some_and(include)`. Two walks would let
   the tree show a row as selected while the cycle skips it.
2. **The file stays the source of truth.** The tree writes text and re-renders the server's answer;
   it keeps no selection state of its own.
3. **A checkbox has two states and the feature has three.** The label carries the meaning, so
   "files only" is words on the row, not a dash.
4. **A folder tick is one rule.** `+ folder/` is what makes the state open-ended; writing one
   `+ path` per current child would silently stop covering files published later.
5. **An untick under a whole ancestor is an exception.** Removing the ancestor's rule would drop
   the folder's siblings, so the untick writes `- folder/`.
6. **No compatibility branch.** The selection file has exactly one grammar and has never shipped in
   another; there is nothing to migrate.
