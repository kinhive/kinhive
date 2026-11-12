# Analysis: Stream a stored blob straight into its destination

## Status

- State: Active
- Readiness: implemented in the same change; this file records the measured write amplification
  before and after, and why the store is read through a public API rather than through its files.
- Source: GH-398
- Snapshot: `main` @ `f7d3c3a`. Anchors are repo-relative. Two citations point at
  `packages/backend/src/sync/staging.rs`, the file this change deletes — they are the code being
  removed, so they resolve on the snapshot and not on the branch.

## Business Input

Source: GitHub issue GH-398, filed while reviewing the disk preflight for GH-395. A blob fetched
into a read-mirror existed on disk three times at once: the network transfer into the store, an
export of that same blob into `data/staging/`, and the destination's temporary file. For a 2 GiB
blob a cycle wrote 6 GiB instead of 4 GiB, and peak occupancy was three copies of the largest
in-flight blob rather than two.

The owner's framing: "Ej jak to jeden blob istnieje w 3 miejscach na raz? Brzmi jak
niedopuszczalnie brzydkie traktowanie przestrzeni." Followed by: "2 karty."

## Linked Work Items

- GH-398 — this analysis.
- GH-399 — the deferred sibling: the steady-state copy left in the store after a cycle completes.
- GH-390 / PR #393 — introduced `BlobStaging` and the byte budget this change removes and re-points.
- `specs/sync-reconciliation.md` § "Multi-Source Download" (SYNC-010).

## Current behavior (verified on `main` @ `f7d3c3a`)

| Concept               | Location                                             | Behavior                                                                                                                                          |
| --------------------- | ---------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------- |
| Staging export        | `packages/backend/src/sync/staging.rs:57`            | `stage_from_store` calls `blobs.export(hash, &path)`, which uses `ExportMode::Copy` — a full byte copy of a blob that is already on this disk.    |
| Staging lifetime      | `packages/backend/src/sync/staging.rs:34`            | `StagedBlob` removes its file on drop, so the copy is short-lived but fully materialized while it exists.                                         |
| Startup clear         | `packages/backend/src/startup.rs:270`                | A crashed cycle leaves staging files behind; startup deletes the directory.                                                                       |
| Batch byte accounting | `packages/backend/src/services/share_service.rs:523` | `batch_bytes` accumulates `StagedBlob::size()`, so the budget bounds staged bytes.                                                                |
| Apply content         | `packages/backend/src/sync/apply.rs:31`              | `FsApplyContent::Staged(PathBuf)` carries a path; the apply phase reads it back through `write_atomic_from_path`.                                 |
| Sync/async bridge     | `packages/backend/src/services/share_service.rs:739` | `apply_batch_with_names` is synchronous and runs inside `spawn_blocking`, while the store's API is asynchronous — the staging path is the bridge. |
| Store version         | `packages/backend/src/startup.rs:179`                | The fs store's options are built here; the raw bytes live at `<blobs>/data/<hex>.data` per `iroh-blobs`' own layout.                              |

Measured cost: for a blob of size S, a cycle writes 3·S. Measured on the branch: an 8 MiB blob
moved 24 MiB of writes through the staging path and 16 MiB through the streaming path (see
`packages/backend/tests/blob_write_amplification.rs`).

## Requirements

- **R1** The staging directory, `BlobStaging` and `StagedBlob` are gone; `startup.rs` neither
  constructs nor clears them.
- **R2** The apply phase streams a blob's bytes out of the store into the destination's temporary
  file; no intermediate file is created.
- **R3** A cycle writes each byte twice — into the store and into the destination. Bound test: a
  cycle over a blob of size S writes at most 2.5·S bytes, measured from the process's write
  counter rather than from wall-clock or free space.
- **R4** `SafeRoot`'s containment contract is unchanged: the temp file is created through the
  parent's directory handle, gets a fresh inode, is renamed with `RENAME_NOREPLACE` for
  `CreateNew`, and a symlink at the target is refused. The existing `safe_root` tests still pass.
- **R5** The apply batch is still flushed at `APPLY_BATCH_BYTE_BUDGET_MIB`; the budget now bounds
  destination bytes rather than staged bytes.
- **R6** A blob that cannot be read from the store records a `ContentFetchFailed` conflict and the
  rest of the plan still applies.
- **R7** Resident growth stays flat in blob size.

## Design decisions

### D1 — Read through a public store API, never the on-disk layout

The fs store keeps raw bytes at `<blobs>/data/<hex>.data`, and this repo builds the store's options
itself. Pointing the destination writer at that path is the cheapest possible fix — zero export,
zero staging — but it hard-codes an upstream internal layout that `iroh-blobs ≥ 0.104` is free to
change, and the protocol migration deliberately pins that version. Rejected on that basis; the fix
must survive the version bump.

### D2 — `export_ranges`, not `export` and not `reader`

`Store::export_ranges` returns an `ExportRangesProgress` yielding
`ExportRangesItem::{Size(u64), Data(Leaf), Error}` — chunks already in the async context, with no
path involved. `Store::reader` returns a `BlobReader` implementing `AsyncRead + AsyncSeek`, which
would need an async adapter inside `spawn_blocking` that cannot await. `export_ranges` hands over
chunks the caller can write without holding a reader across the blocking boundary, so it wins.

The export yields one leaf per block (1 KiB at the pinned block size), so the reader coalesces them
into `STREAM_CHUNK` blocks: a large blob reaches the destination in a bounded number of writes
rather than one write per kilobyte.

### D3 — The synchronous apply phase meets the async store over a bounded channel

`ChunkSource` is a synchronous trait: `expected_len`, `next_chunk`, `rewind`. `BlobSource`
implements it by spawning one task on the runtime that reads the export stream and pushes coalesced
blocks into a channel of four, then blocking the caller for the next block. The writer's pace drives
the read, so at most five blocks (1.25 MiB at `STREAM_CHUNK` = 256 KiB) are resident per in-flight
blob regardless of the blob's size.

Reading a chunk blocks the calling thread, so the trait's contract is "call me from a blocking
context". Both call sites honour it: the apply batch already runs inside `spawn_blocking`, and
`apply_remote_content` now moves its write onto the blocking pool. A call from a runtime worker
panics with tokio's own message rather than silently stalling the runtime.

### D4 — `SafeRoot` gains a streaming method; the path variant stays

`write_atomic_from_chunks(rel, source, mode)` goes through the same `write_atomic_with` helper as
`write_atomic` and `write_atomic_from_path`, so containment, the symlink refusal and
`renameat2(RENAME_NOREPLACE)` are shared rather than reimplemented. `write_atomic_from_path` stays:
the single-file `apply_remote_content` path and the memory-budget test still use it.

The source is rewound at the start of every write, because a `CreateNew` whose target is occupied by
a case-fold collision is retried under an alias. Re-reading the source beats buffering the file.

### D5 — The batch byte budget stays, re-pointed

`apply_batch_byte_budget` still bounds how much one apply batch may hold, but it now bounds
destination bytes rather than staged bytes. The flush condition keeps its shape; `batch_bytes` is
fed from `BlobSource::size()` instead of `StagedBlob::size()`. The value is read from the store's
own `BlobStatus::Complete { size }` rather than from the manifest, so a source can never under- or
over-read what the store actually holds.

### D6 — Failure semantics are unchanged

A blob that cannot be read from the store still records a `ContentFetchFailed` conflict against its
path and the rest of the plan still proceeds. The store's error arrives as the first failing chunk
and aborts only that file's write; the temporary file is removed by `write_atomic_with`'s existing
error path, so a truncated file is never renamed into place. `write_and_sync_from_chunks` also
compares the byte count against `expected_len`, so a short source is an error rather than a silently
truncated mirror file.

## Acceptance criteria

- [x] `BlobStaging`, `StagedBlob` and the `data/staging` directory are gone; `startup.rs` no longer
      constructs or clears them.
- [x] The apply phase streams a blob's bytes from the store into the destination temp file; no
      intermediate file is created.
- [x] A cycle writes each byte twice. Bound test: `a_cycle_writes_each_byte_twice` — an 8 MiB blob
      writes 16 MiB (200%), budget 250%. The same test reports 300% and fails when the store→staging
      export is reintroduced.
- [x] `SafeRoot`'s containment contract is unchanged; the existing `safe_root` tests pass unchanged.
- [x] The apply batch is still flushed at `apply_batch_byte_budget`.
- [x] A blob that cannot be read from the store records a `ContentFetchFailed` conflict and the rest
      of the plan still applies (`a_cycle_that_cannot_fetch_a_blob_records_it_and_keeps_the_rest`).
- [x] `memory_budget_c4_blob_fetch_growth_is_flat_in_blob_size` still passes.

## Out of scope

- The steady-state copy in the store after a cycle completes — GH-399.
- Blob GC and per-share quota (GH-251).
- Making the whole apply phase async; only the content write changes.
- Any change to how blobs are fetched or verified.

## Why this survives the protocol migration

The protocol work (GH-374) keeps `iroh-blobs` as the blob transport: § A.2 states "Not blob
transfer… Replacing iroh-blobs is out of scope", and the migration table moves it to
`iroh-blobs ≥ 0.104` rather than removing it. What leaves the tree is `iroh-docs` and
`iroh-gossip`. The waste this change removes lives in our own sync/async bridge to `iroh-blobs`, so
it is not scheduled to disappear on its own — and the fix deliberately does not depend on the
store's internal file layout, precisely because that version bump is coming.
