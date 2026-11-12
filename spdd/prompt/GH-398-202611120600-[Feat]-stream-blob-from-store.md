# Canvas: Stream a stored blob straight into its destination

Story: GH-398. Analysis: `spdd/analysis/GH-398-202611120600-[Analysis]-stream-blob-from-store.md`.
Snapshot: `main` @ `f7d3c3a`; anchors are repo-relative. `sync/staging.rs` is the file this change
deletes and `tests/blob_write_amplification.rs` the test it adds.

## R — Requirements

Remove the store→staging→destination copy of a fetched blob, so the apply phase reads the blob's
bytes out of the local store and streams them into the destination's temporary file. Each byte is
written twice per cycle instead of three times, and peak occupancy drops from three copies of the
in-flight blob to two.

## E — Entities

| Entity                    | Kind             | Change                                                                                          |
| ------------------------- | ---------------- | ----------------------------------------------------------------------------------------------- |
| `BlobStaging`             | struct, deleted  | The `data/staging` directory and its startup clear.                                             |
| `StagedBlob`              | struct, deleted  | A staged file's path plus size, removed on drop.                                                |
| `BlobSource`              | struct, added    | A blob in the local store, read on demand: `store`, `hash`, `size`, and the open export stream. |
| `ChunkSource`             | trait, added     | `expected_len`, `next_chunk`, `rewind` — a synchronous byte source for `SafeRoot`.              |
| `FsApplyContent`          | enum, changed    | `Staged(PathBuf)` becomes `Blob(Box<dyn ChunkSource>)`.                                         |
| `SafeRoot`                | struct, extended | `write_atomic_from_chunks(rel, source, mode)` beside the existing path and byte variants.       |
| `AppState`                | struct, changed  | `blob_staging` removed.                                                                         |
| `stage_blob_multi_source` | fn, renamed      | `fetch_blob_multi_source`, returning `(BlobSource, bool)`.                                      |

## A — Approach

1. Add `sync::blob_stream::BlobSource`. It holds the store, the hash and the blob's size, and opens
   `store.export_ranges(hash, ..).stream()` on the first chunk. One task on the runtime reads the
   stream, coalesces leaves into `STREAM_CHUNK` blocks and pushes them into a channel of four;
   `next_chunk` blocks for the next block. `rewind` closes and reopens the stream.
2. Add `ChunkSource` to `sync::safe_root` and `SafeRoot::write_atomic_from_chunks`. It rewinds the
   source, then goes through the same `write_atomic_with` helper as the other two write variants, so
   containment, the symlink refusal and `RENAME_NOREPLACE` are shared.
3. Change `FsApplyContent::Staged(PathBuf)` to `Blob(Box<dyn ChunkSource>)` and thread `&mut`
   through `apply_action` / `write_mapped` / `write_content`, because a source is consumed by the
   write and rewound for a retry.
4. Rename `stage_blob_multi_source` to `fetch_blob_multi_source` and return a `BlobSource`. Its size
   comes from `store.status(hash)` (`BlobStatus::Complete { size }`), so it always matches what the
   store holds.
5. Delete `sync/staging.rs`, the `blob_staging` field and its startup clear; feed `batch_bytes` from
   `BlobSource::size()`.
6. Move the `apply_remote_content` write onto the blocking pool, since it now blocks on the store.
7. Add `tests/blob_write_amplification.rs`: fetch an 8 MiB blob across a real endpoint, apply it, and
   assert the process wrote at most 2.5·S bytes.

## S — Structure

```
share_service::sync_read_mirror_once
  └── fetch_blob_multi_source ──► BlobSource { store, hash, size }
        └── (fetch into store when absent)
  └── flush_apply_batch ──► spawn_blocking
        └── apply_batch_with_names
              └── write_content
                    └── SafeRoot::write_atomic_from_chunks
                          ├── source.rewind()
                          ├── create_temp(parent dirfd)
                          ├── write_and_sync_from_chunks  ◄── ChunkSource::next_chunk
                          │     └── BlobSource ──► export_ranges stream (runtime task)
                          └── renameat2(RENAME_NOREPLACE | rename)
```

## O — Operations

| Operation                    | Trigger                       | Effect                                                                    |
| ---------------------------- | ----------------------------- | ------------------------------------------------------------------------- |
| `BlobSource::next_chunk`     | apply phase, per stream block | Blocks for the next coalesced block; spawns the reader on the first call. |
| `BlobSource::rewind`         | start of each write pass      | Reopens the export stream from offset 0.                                  |
| `write_atomic_from_chunks`   | one file's content write      | Temp file through the parent dirfd, streamed, renamed into place.         |
| `fetch_blob_multi_source`    | one planned file with content | Store hit returns a source; a miss fetches from trusted providers first.  |
| `write_and_sync_from_chunks` | inside the temp-file write    | Writes each block, then compares the total against `expected_len`.        |

## N — Norms

- Read the store through a public API; never through its on-disk layout (D1).
- `ChunkSource::next_chunk` blocks: call it from a blocking context only (D3).
- Containment is shared, not reimplemented: every write goes through `write_atomic_with` (D4).
- A source that ends short is an error, never a truncated mirror file (D6).
- No intermediate file for a file's content, ever (R2).

## S — Safeguards

| Risk                                                      | Guard                                                                                                             |
| --------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------- |
| A truncated blob is renamed into place                    | `write_and_sync_from_chunks` compares the byte count against `expected_len`; the temp file is removed.            |
| A store error aborts the whole cycle                      | The error surfaces as a failing chunk, which fails that file's write; the cycle records a conflict and continues. |
| Blocking on a runtime worker stalls the reactor           | Both call sites run on the blocking pool; a misuse panics with tokio's own message.                               |
| A retried write (case-fold alias) reads a consumed source | `rewind` reopens the stream instead of buffering the file.                                                        |
| The batch budget stops bounding anything                  | `batch_bytes` is fed from `BlobSource::size()`, read from `BlobStatus::Complete`.                                 |
| The fix hard-codes an upstream layout                     | `export_ranges` only; no path into the store's `data/` directory.                                                 |

## Verification

- `packages/backend/tests/blob_write_amplification.rs` — `a_cycle_writes_each_byte_twice`: 8 MiB blob,
  measured 16 MiB written (200%), budget 250%; the same test reports 300% and fails with the removed
  export reintroduced.
- `packages/backend/src/sync/blob_stream.rs` — the stored bytes stream in order in blocks no larger
  than `STREAM_CHUNK`; a rewind replays them; a missing hash is an error, not an empty file.
- `packages/backend/src/sync/safe_root.rs` — the existing containment tests pass unchanged.
- `packages/backend/tests/memory_budget.rs` — `memory_budget_c4_blob_fetch_growth_is_flat_in_blob_size`.
- `packages/backend/tests/mirror_cycle_fetch_failure.rs` —
  `a_cycle_that_cannot_fetch_a_blob_records_it_and_keeps_the_rest`.
- `pnpm test:backend` (nextest, `--test-threads 2`), `cargo fmt --check`,
  `cargo clippy --tests -D warnings`, `pnpm check:spec-links`.
