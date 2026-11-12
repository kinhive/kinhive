# Prompt: Bound the C4 and C5 memory growth vectors

## Context

Read `spdd/analysis/GH-390-202611112230-[Analysis]-memory-bounds-for-512mb-target.md` first. It
records the two measured vectors, the bounds chosen and the behaviour at each bound.

Story: GH-390, child of initiative GH-391. This branch stacks on `fix/389-fetch-cause-and-error-phase`
(PR #392), which rewrote the provider loop this change bounds.

## What to build

1. **`packages/backend/src/sync/staging.rs`** — `BlobStaging` (a directory) and `StagedBlob` (a
   path plus size, removed on drop). `stage_from_store` exports a complete blob from the local
   store to a fresh staging file. `clear` empties the directory at startup.

2. **`packages/backend/src/sync/retry_ledger.rs`** — `PeerRetryLedger`: consecutive-failure
   bookkeeping with `MAX_TRACKED_PEERS` (64) entries, `DEFAULT_FAILURE_THRESHOLD` (3),
   `PARK_INITIAL` (30 s) doubling to `PARK_MAX` (600 s). At the cap the oldest entry is evicted; a
   success drops the entry.

3. **`packages/backend/src/sync/multi_source_download.rs`** — `stage_blob_multi_source` replaces
   `get_bytes_multi_source`: it consults the ledger, skips parked providers, records outcomes, and
   returns a `StagedBlob`. A fetch whose every trusted provider is parked fails without dialling.

4. **`packages/backend/src/sync/apply.rs`** — `FsApplyWork.content: FsApplyContent` replaces
   `bytes: Option<Bytes>`; `FsApplyContent::{None, Empty, Staged(PathBuf)}`.

5. **`packages/backend/src/sync/safe_root.rs`** — `write_atomic_from_path` streams a file into the
   destination's temporary file through `STREAM_CHUNK` (256 KiB), keeping the containment and
   rename contract.

6. **`packages/backend/src/services/share_service.rs`** — `sync_read_mirror_once` stages each blob,
   flushes the apply batch when its staged bytes reach `apply_batch_byte_budget`, and threads the
   name index across passes. `apply_remote_content` writes from the staged path.

7. **`packages/backend/tests/memory_budget.rs`** — two tests:
   - `memory_budget_c4_blob_fetch_growth_is_flat_in_blob_size` — fetch a 32 MiB and a 256 MiB blob
     into a joined replica and assert growth is comparable, within `C4_BLOB_FETCH_BUDGET_KIB`.
   - `memory_budget_c5_unreachable_peers_stay_bounded` — 50 unreachable peers, several fetch
     cycles, assert peak within `C5_UNREACHABLE_PEERS_BUDGET_KIB` and that the ledger stayed capped.

## Constraints

- No workflow changes: the `Rust Memory Budget Tests` CI step already runs the whole target.
- English in code, comments, commits and the PR body; comments state the present, never history.
- The budget constants must sit below the pre-fix peaks (795 MiB C5, 567 MiB C4).
- `cargo fmt --check`, `clippy --tests -D warnings`, `pnpm test:backend` must pass.
