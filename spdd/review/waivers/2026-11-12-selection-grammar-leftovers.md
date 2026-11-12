## 2026-11-12 — fix(sync): drop the retired exclusion grammar from the selection docs and report the missing-file selection

- **Author:** autonomous-maintenance-agent
- **Scope:** `docs/12-joiner-quickstart.md`, `docs/12-joiner-quickstart.pl.md`,
  `packages/backend/src/handlers/selection.rs`, `packages/backend/tests/selection_api.rs`,
  `packages/backend/src/api_types.rs`, `specs/sync-reconciliation.md` (SYNC-012, SYNC-016).
- **Why lightweight:** Documentation and API-reporting follow-up to the merged selection work
  (`#411`, `#438`), no new business logic. The joiner quickstart still described the retired
  gitignore exclusion grammar (subtree pruning, `!pattern` negation, the `*` + `!projects/**`
  opt-in example) after the file became an inclusion list, so a joiner following it wrote a file
  the parser rejects and downloaded nothing. The same pass fixes the API: `describe()` treated a
  missing selection file as an empty one, so `GET /api/shares/{id}/selection` answered
  `selectedPaths: 0` on a Space the cycle mirrors whole. `read_selection_text` now returns
  `Option<String>` and `describe` reports every manifest path as selected when there is no file.
  The method was needed by the close-out of #432, which also removed the Canvas that ordered a
  version marker and a compatibility evaluator for a format that never shipped.
- **Verification:** `cargo fmt --check`, `cargo clippy --tests -D warnings`,
  `cargo nextest run --test selection_api --test selective_sync`, `pnpm check:spec-links`,
  `pnpm check:openapi:generated`.
