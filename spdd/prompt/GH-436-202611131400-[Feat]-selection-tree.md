# GH-436 — [Feat] Selection UI: manifest tree with the folder states

<!-- prettier-ignore -->
Date: 2026-11-13
State: implemented
Story: [User Story 436](https://github.com/kinhive/kinhive/issues/436)
Analysis: [GH-436 analysis](../analysis/GH-436-202611131400-%5BAnalysis%5D-selection-tree-manifest-payload.md)

## R — Requirements

A peer mirroring a subset of a joined Space ticks folders and files in a tree instead of hand-writing patterns, and sees what lands on disk — including what a tick means for files that do not exist yet. The surface shows the download pane and the publish pane side by side; the one that does not apply is disabled with a reason rather than hidden.

## E — Entities

`ManifestPathRecord { relativePath, kind, selected, state, rule, inherited, sizeBytes }`, `ShareSelectionResponse.manifest`, `SelectionDecision { include, pattern, via_ancestor }`, `FolderState { whole, files, none, exception }`, `FolderRow`, `FileRow`.

## A — Approach

The payload is the existing selection response plus one row per manifest path, so the tree and the rule list come from one round trip and cannot disagree. The state comes from the same grammar walk `selects` uses — `SelectionRules::decide` — so "selected" and "which rule decided it" are one implementation. The tree folds those rows into folder rows client-side and writes selection text; the file stays the source of truth.

## S — Structure

- `packages/backend/src/fs/selection.rs` — `SelectionDecision`, `SelectionRules::decide`, and `selects` delegating to it.
- `packages/backend/src/api_types.rs` — `ManifestPathRecord`; `manifest` on the response.
- `packages/backend/src/handlers/selection.rs` — `manifest_rows`, `manifest_sizes`, `manifest_records`.
- `packages/backend/src/routes.rs` — the schema registration.
- `packages/web/src/client/home/selectionTree.mts` — tree derivation and the two rule writers.
- `packages/web/src/client/components/SelectionTreePanel.tsrx` — the tree surface.
- `packages/web/src/client/components/ShareDetails.tsrx` — both panes, the save flow and the plan effect.
- `packages/web/src/client/api-rest.mts`, `api-data.mts`, `cache/queryKeys.mts`, `api-contracts.mts` — the two client calls.
- `packages/web/src/client/i18n/{en,pl}.mts` — the `selection.*` keys.
- `specs/ui-components.md` § "Download Selection" — SELTREE-001…007.

## T — Tests

- `packages/backend/tests/selection_api.rs` — the manifest rows on a missing file, the four states under `+ photos/` and `- photos/raw/`, the published size from the meta document, and a path with no meta entry carrying no size.
- `packages/web/src/client/home/selectionTree.test.mts` — the four folder states, tree ordering, and the rule text each tick writes.
- `packages/web/src/client/components/__tests__/SelectionTreePanel.test.mts` — each state rendered with its consequence, the parse error disabling save, and a row with no size.
- `packages/web/e2e/ui-smoke.spec.mts` — the section on a joined Space with both panes.
