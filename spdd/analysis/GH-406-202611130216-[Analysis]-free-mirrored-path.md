# Analysis: Freeing a mirrored path from disk without dropping it from the selection

## Status

- State: Active
- Readiness: implemented in the same change; this file records the settled forks, the projection
  shape and the restore path.
- Source: GH-406.
- Parent: GH-309 (selective sync), implemented; selection v2 landed in GH-438, grammar leftovers
  fixed in GH-447.

## Business Input

A peer mirroring a subset of a joined Space has one lever for getting disk back: remove the whole
Space. There is no per-path surface anywhere in the API — `/api/shareRemove` removes a Space, and
the only reclamation is the blob purge that runs on removal. A user who mirrored one large file
therefore faces a choice between keeping everything and re-fetching everything.

Two facts make the missing surface cheap:

- The blob store is shared per Space, so removing one mirrored file does not have to touch the
  blob: `list_referenced_hashes` feeds the reclaim live set, so a hash stays alive exactly as long
  as some `mirror_entries` row still references it.
- Re-materializing a file whose blob is still in the store costs no network:
  `fetch_blob_multi_source` returns a local hit through `stored_blob_source` before it looks at any
  provider.

## Decisions taken

**D1 — Ship now as a read-mirror-only feature.** Settled by the owner (Q1 option (a)). The watcher
runs only on write-capable shares, so freeing is safe on a read mirror today and destructive on a
write share: `full_scan` treats "tracked but not on disk" as removed and publishes a tombstone,
deleting the path for the owner and every member. The endpoint therefore refuses a write-capable
share with one error naming why. Nothing in this card is thrown away by rung 4 (GH-451): the
endpoint, the `Freed` kind and the restore path all survive; only the refusal becomes unnecessary
once Delete is a separate right in the manifest log.

**D2 — The discriminator is `WatcherManager::has_watcher`, not `get_read_mirror_root`.**
`start_bidirectional_sync` persists the read-mirror root too (`share_service.rs`), so the presence
of a root says nothing about capability. A `Read` join goes to `start_read_sync_background` and gets
no watcher at all.

**D3 — `Freed` is a distinct projection kind, not a reuse of `Available`.** `(Available, true) =>
Create` is the mechanism by which a selection change re-materializes a path, so reusing `Available`
for "freed" makes the reconciler re-create the path on the next cycle. This is the structural
reason the card needs its own kind, independent of what the UI wants to display. `Freed` lives in
`store/mirror_state/mod.rs` only: it is an app-local projection, never a protocol type, because
`reconciler` and `mirror_state` stay in the app (protocol split § B.1, § B.6 rung 5) and the
protocol crate's enums are append-only with permanent tags under FRAME-1.

**D4 — A freed path's metadata tracks the owner's current version.** A new owner version while the
path is freed produces a metadata-only `MarkFreed` action, so a later restore materializes the
current content rather than the version that was freed. The action must not become `MarkAvailable`:
that is what the selection re-materializes.

**D5 — A freed path the owner stops sharing is forgotten, never deleted.** Same reasoning as an
`Available` row: there is no local file behind it, so a delete would be a tombstone for nothing.

**D6 — The response states a per-node consequence, not a protocol guarantee.** The plan has already
answered "does a read-mirror serve content" — no, not by default: Serve is minted separately from
Read and a node joins a Space's provider set only while its holder activates serving (R5 P-CAP-14,
§ 5.5). The blob copy is a fetch cache and a possession proof, not a provider obligation. The
response therefore says the blob "stays in this node's store" and that a read mirror "serves no
content unless it activates serving", never that the content remains available to other peers.

## Current behavior (verified on `main` @ `01d1500`)

| Concept          | Location                                                 | Behavior                                                                                          |
| ---------------- | -------------------------------------------------------- | ------------------------------------------------------------------------------------------------- |
| Projection kinds | `packages/backend/src/store/mirror_state/mod.rs:19`      | `Mirrored`, `LocalExtra`, `Available`, `Unknown`; the cursor reads `mirrored` and `available`.    |
| Selection plan   | `packages/backend/src/reconciler/engine.rs:281`          | `(Available, true) => Create` — the arm that would undo a free if `Available` were reused.        |
| Apply dispatch   | `packages/backend/src/sync/apply/dispatch.rs:114`        | `MarkAvailable` is a metadata-only success; `Forget` drops the row.                               |
| Watcher start    | `packages/backend/src/services/share_service.rs:994`     | `start_bidirectional_sync` starts the watcher and persists the read-mirror root.                  |
| Read join        | `packages/backend/src/handlers/join_pipeline.rs:651`     | A `Read` join goes to `start_read_sync_background` and gets no watcher.                           |
| Watcher scan     | `packages/backend/src/fs/scan.rs:390`                    | "Tracked but not on disk" becomes a removal, which is why a write share must refuse a free.       |
| Blob liveness    | `packages/backend/src/store/mirror_state/mod.rs:487`     | `list_referenced_hashes` feeds the reclaim live set; a row keeps its blob alive.                  |
| Local-hit path   | `packages/backend/src/sync/multi_source_download.rs:193` | `stored_blob_source` answers from the local store before any provider is dialled.                 |
| Mirror root      | `packages/backend/src/store/mirror_state/mod.rs:356`     | `get_read_mirror_root` — present for owned Spaces too, so it is not the read/write discriminator. |

## Requirements

- **R1** `POST /api/shareFreePath` with `{shareId, relativePath}` removes the mirrored file from the
  read-mirror root and leaves the Space's blob store untouched.
- **R2** The endpoint refuses a write-capable share with one error naming why; `has_watcher` is the
  check.
- **R3** The path stays visible with its content hash and revision under `Freed`, and the selection
  manifest includes it.
- **R4** The reconciler emits no `Create` for a freed path on later cycles.
- **R5** An explicit restore flips the row back to `Mirrored` and performs no network fetch while
  the blob is local.
- **R6** Freeing a path that is not mirrored, or whose file is already gone, succeeds idempotently
  and records no conflict.
- **R7** Freeing a path does not touch any other path sharing the same content hash.
- **R8** The response states how much disk was actually freed and that the blob remains, worded as a
  per-node consequence of serving being off by default.
- **R9** A freed path's metadata tracks the owner's current version, and a path the owner stops
  sharing is forgotten rather than deleted.

## Out of scope

- Freeing a whole directory in one call.
- Purging a blob no path references any more: that is the existing reclaim path.
- Any UI work beyond the state the endpoints expose.
- Uniform free-on-any-share semantics, which belong to rung 4 (GH-451) with the manifest log.

## Verification

The contract is Rust tests and runs unattended: `cargo nextest run --manifest-path
packages/backend/Cargo.toml`. No mount and no root needed — every case drives a temp mirror root.
Bound tests: `packages/backend/tests/mirror_free.rs` (eight cases), `reconciler::plan::tests`
(`a_freed_path_is_not_replanned`, `a_freed_path_that_disappears_is_forgotten`),
`services::mirror_free::tests` (the note and its byte formatting).
