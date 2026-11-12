# Analysis: Selective sync via a local `.kinhive-select`

## Status

- State: Active
- Readiness: implemented in the same change; this file records the settled forks, the
  projection shape and the demotion arithmetic.
- Source: GH-309.

## Business Input

A joined Space mirrors everything the owner publishes. A peer that wants a subset — a laptop
mirroring documents but not media, a NAS keeping the archive — has no lever: the grant is
all-or-nothing and the read-mirror cycle reconciles the whole manifest. The selection is local
policy, so it needs no owner involvement and changes nothing about what the node is authorized
to read.

The name is `.kinhive-select`, not `.kinhiveignore`. That file already means "do not publish" on
a write-capable share (`specs/watcher-behavior.md` WATCH-001..003); one word must not carry two
meanings depending on capability.

## Linked Work Items

- GH-309 — this analysis.
- GH-406 — sibling card that frees an already-mirrored path; it reuses the `PathKind::Available`
  row this change adds.
- `specs/sync-reconciliation.md` § "Selective Sync" (SYNC-012, SYNC-013);
  `specs/watcher-behavior.md` § "Ignore Patterns" (WATCH-010).

## Current behavior (verified on `main` @ `eba657b`)

| Concept               | Location                                                 | Behavior                                                                                                            |
| --------------------- | -------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------- |
| Ignore parser         | `packages/backend/src/fs/ignore_patterns.rs:56`          | `IgnoreRules::parse` — gitignore syntax, reused verbatim for the selection.                                         |
| Projection kinds      | `packages/backend/src/store/mirror_state/mod.rs:19`      | `Mirrored`, `LocalExtra`, `Unknown`. The cursor reads `path_kind = 'mirrored'` only (`:160`, `:188`).               |
| Plan                  | `packages/backend/src/services/share_service.rs:447`     | Rebuilt from the document every cycle, so inclusion can be decided from the current file with no cursor to rewind.  |
| Provider registration | `packages/backend/src/services/share_service.rs:415`     | `register_batch` registers every manifest hash for every granted peer — "has the manifest ⇒ has the blob".          |
| Fetch                 | `packages/backend/src/sync/multi_source_download.rs:181` | Providers from the registry, trust-filtered; a failure is recorded in the per-provider retry ledger.                |
| Missing-entry answer  | iroh-blobs 0.103.1 `provider.rs:412-424`                 | `export_bao_impl` answers `NotFound`; `HandleGetError::code()` maps everything but `ClientError` to `ERR_INTERNAL`. |

## Requirements

- **R1** A path matched by `.kinhive-select` is never fetched and never materialized.
- **R2** Its metadata stays visible: hash and revision in the projection, and an API that tells
  "available, not on disk" from "never selected".
- **R3** Removing the pattern re-plans the path on the next cycle without a restart.
- **R4** Ignoring an already-synced path leaves the local file in place.
- **R5** A path absent because of the selection never produces a tombstone or a delete.
- **R6** A blob shared by an included and a selected-out path is fetched once.
- **R7** The selection appears in no network message.
- **R8** A provider answering `ProviderError(3)` is demoted for that hash only, bounded and with a
  TTL, and never in the retry ledger.
- **R9** The retry ledger's SYNC-009 contract is unchanged.

## Decisions taken

> **Superseded in part by #438.** The selection file is an inclusion list parsed by
> `fs::selection.rs`; `SelectionMatcher` no longer wraps `IgnoreRules`. The projection, cursor and
> demotion decisions below still hold.

- **Selection is a second matcher, not a flag on `IgnoreMatcher`.** `SelectionMatcher` wraps the
  same `IgnoreRules` and inverts the meaning: `selects_rel` answers "download this", and the root
  selection file is never selected. Sharing the parser keeps one gitignore implementation.
- **`PathKind::Available` carries the metadata.** A selected-out path gets a row with its content
  hash and revision, so the reconciler can tell an excluded-but-known path from one it has never
  seen, and a later inclusion plans a `Create` from the row it already holds.
- **Two new actions, not a flag on `Create`.** `MarkAvailable` records metadata and writes no
  file; `Forget` drops a row with no local file behind it. Keeping them distinct is what makes
  "a selected-out path never produces a delete" a property of the action set rather than of a
  conditional inside the apply loop.
- **The cursor reads `mirrored` and `available`.** Filtering `available` out would make every
  selected-out path look new on every cycle and re-plan it forever.
- **A newly excluded mirrored path is left alone.** The row stays `Mirrored` and the file stays
  on disk: the selection governs fetching, not deletion. Freeing an already-mirrored path is
  #406's job.
- **Demotion is keyed `(provider, hash)` with a TTL and a cap.** The retry ledger is keyed by
  provider alone and its SYNC-009 contract means "peer unreachable"; a peer that answers promptly
  is reachable. 256 pairs, 300 s TTL, least-recently-demoted eviction.
- **Registration is a candidate set.** `register_batch` still registers every manifest hash for
  every granted peer — that is the only cheap way to seed the registry — but the fetch no longer
  treats it as an assertion: a hash with no registered provider falls back to every trusted peer
  of the space once, and the demotion set narrows it from the answers.

## Bound tests

`packages/backend/tests/selective_sync.rs`: `a_selected_out_path_is_never_fetched`,
`selection_metadata_stays_visible`, `removing_a_pattern_materializes_the_path`,
`ignoring_a_synced_path_keeps_the_file`, `a_selected_out_path_produces_no_tombstone`,
`a_shared_blob_is_fetched_once`, `the_selection_file_is_never_published`,
`a_missing_blob_demotes_one_hash_not_the_provider`, `the_demotion_set_is_bounded`,
`the_retry_ledger_still_means_unreachable`, `the_available_kind_survives_a_reload`.

Unit coverage: `fs::ignore_patterns::tests` (selection parsing and refresh),
`reconciler::plan::tests` (selection-aware planning), `sync::blob_demotion::tests` (TTL, per-hash
keying, cap).
