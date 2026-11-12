# Analysis: Bounding the two memory growth vectors behind the 512 MiB target

## Status

- State: Active
- Readiness: implemented in the same change; this file records the measured causes, the bounds
  chosen and the behaviour at each bound.
- Source: GH-390 (initiative GH-391)

## Business Input

Source: GitHub issue GH-390. A node carrying 11 Spaces whose peers no longer exist climbed from
**40 MiB to 795 MiB RSS in ~9 s**, was killed, restarted, and repeated. The same binary on an empty
data dir sits at **34 MiB, flat for 60 s**. A second vector: a 600 MiB blob fetched into a joined
Space's mirror raised RSS to **567 MiB**. The owner's target is that the backend fits in **512 MiB**
with documented maxima (initiative GH-391, configurations C4 and C5, 256 MiB each).

Both vectors are the same shape — a per-item structure with no maximum — and both are invisible to
the existing component-level memory tests, which cover the reconciler, the mirror cursor, the
`BlobShareIndex` and the name-map index/cache but never drive a fetch or an apply batch.

## Linked Work Items

- GH-390 — this analysis.
- GH-391 — the initiative: the C1..C5 configuration table and the 256 MiB budgets this change
  implements for C4 and C5.
- GH-389 / PR #392 — the fetch-cause work this branch stacks on; it owns the provider loop C4 is
  bounded inside.
- `specs/sync-reconciliation.md` § "Multi-Source Download" (SYNC-009, SYNC-010).

## Current behavior (verified on `fix/389-fetch-cause-and-error-phase` @ `7ea20ad`)

| Concept                    | Location                                                      | Behavior                                                                                                                                              |
| -------------------------- | ------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------- |
| Whole-blob materialisation | `packages/backend/src/sync/multi_source_download.rs:170`      | `get_bytes_multi_source` returns the blob as `Bytes` after the fetch, so the store's copy is read back into RAM a second time.                        |
| Batch accumulation         | `packages/backend/src/services/share_service.rs:475`          | Every fetched file is pushed into `apply_batch: Vec<FsApplyWork>` before one blocking apply; the batch is bounded by item count only, never by bytes. |
| Apply payload              | `packages/backend/src/sync/apply.rs:21`                       | `FsApplyWork { bytes: Option<Bytes> }` holds the whole file in the work item, so peak = sum of the batch's file sizes.                                |
| Write path                 | `packages/backend/src/sync/safe_root.rs:200`                  | `write_atomic` takes `&[u8]`; there is no streaming variant, so even a single large file is written from a fully resident buffer.                     |
| Per-provider retry state   | `packages/backend/src/store/content_provider_registry.rs:180` | `DownloadStatsTracker` keeps one `ProviderStatsInner` per provider id forever, with no cap and no eviction.                                           |
| Provider redial            | `packages/backend/src/sync/multi_source_download.rs:229`      | `fetch` walks every trusted provider on every cycle with no memory of previous failures, so a dead peer is dialled again on the next tick.            |
| Supervisor redial          | `packages/backend/src/handlers/join_pipeline.rs:517`          | The doc-sync supervisor re-dials ticket peers on a backoff capped at 60 s, per Space, forever.                                                        |

The measured climb is the sum of those: each cycle creates a fresh connection attempt and a fresh
`Bytes` buffer per unreachable peer, and nothing in the fetch path remembers that the peer failed.

## Requirements

- **R1** The share-path fetch must not hold a whole blob in RAM: content is staged on disk and the
  apply phase streams it to its destination.
- **R2** The apply batch must carry a byte budget, not only an item count, and flush when it is
  reached.
- **R3** Per-provider retry state must be bounded: a documented maximum number of tracked
  providers, a documented failure threshold, and a defined behaviour at both (evict the oldest
  entry; park the provider).
- **R4** A parked provider must stop being dialled until its cooldown expires, with the cooldown
  doubling to a documented cap.
- **R5** Both configurations get a test in `packages/backend/tests/memory_budget.rs` using the
  existing `RssSampler` and `MEASUREMENT_LOCK`, and the C4 test measures two blob sizes and asserts
  comparable growth — that is what distinguishes streaming from a bigger buffer.
- **R6** The budget constants must sit below the pre-fix peaks (795 MiB for C5, 567 MiB for C4) so
  the guard fails on the old behaviour.

## Strategic Approach

### (a) Stage fetched blobs on disk, apply from the path — CHOSEN

`stage_blob_multi_source` returns a `StagedBlob` (a path plus a size, removed on drop) instead of
`Bytes`. `FsApplyWork` carries `FsApplyContent::{None, Empty, Staged(PathBuf)}`, and
`SafeRoot::write_atomic_from_path` streams the staged file into the destination's temporary file
through a fixed `STREAM_CHUNK` buffer, then renames it into place. The containment contract is
untouched: the temp file is still created through the root's directory handle, still gets a fresh
inode, and is still renamed with `renameat2(RENAME_NOREPLACE)` for creates.

Resident cost becomes O(1) in blob size: the store pages the transfer to disk, `export` copies it
with its own 1 MiB buffer, and the apply streams it with 256 KiB. Disk cost is bounded by the
batch byte budget, which flushes the batch when the staged total reaches it.

Rejected: (b) keep `Bytes` but cap the batch at one file. That bounds the batch sum but not the
largest file, so the 600 MiB blob still materialises 567 MiB. (c) mmap the blob file. It bounds
nothing the OS cannot reclaim and adds a SIGBUS surface on a full disk.

### (d) Cap and park per-provider retry state — CHOSEN

`PeerRetryLedger` holds at most `MAX_TRACKED_PEERS` (64) entries; at the cap the entry with the
oldest last-failure is evicted, so the ledger is a bound rather than a history. A provider that
fails `PROVIDER_FAILURE_THRESHOLD` (3) consecutive times is parked for `PARK_INITIAL` (30 s),
doubling to `PARK_MAX` (600 s); a success drops its entry entirely. A fetch whose every trusted
provider is parked fails immediately with a message saying so, instead of dialling anyone.

Rejected: (e) unbounded map with a TTL sweep. A sweep is still O(peers) memory between passes and
the bound would be a function of the sweep interval, not of the configuration.

## Decisions taken

- **The batch flush is by staged bytes, not by file count.** A plan of 10 000 tiny files and a plan
  of 3 large ones must both stay inside the same budget, and only a byte bound expresses that.
- **The staging directory is cleared at startup.** A crashed cycle leaves its staged files behind
  and nothing references them; clearing at startup is cheaper than tracking them.
- **The ledger is keyed by provider id string**, matching `DownloadStatsTracker`, so the two
  structures answer about the same key.
- **`DownloadStatsTracker` keeps its unbounded map.** It is the observability surface the API
  exposes and is bounded in practice by the provider set; the retry state that grows with failed
  attempts lives in the ledger, which is capped.

## Verification

- `pnpm test:backend:memory` runs the C4 and C5 budget tests by name.
- The retry-state cap is asserted by `retry_ledger::tests::the_ledger_never_tracks_more_than_the_cap`
  and the park behaviour by `a_provider_is_parked_after_the_threshold`.
- The C4 test measures a 32 MiB and a 256 MiB blob and asserts growth is comparable, which fails
  if the fetch materialises the blob.
