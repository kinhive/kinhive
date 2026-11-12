# Analysis: A disk preflight for a read-mirror cycle

## Status

- State: Active
- Readiness: implemented in the same change; this file records the arithmetic, the syscall
  boundary and the behaviour at each edge.
- Source: GH-395 (origin: baterja on GH-393 — "Is the whole target file size reserved on the
  disk? It could be a nice addition to know if there's enough space to download everything.")

## Business Input

A joined Space's read-mirror cycle already knows its plan's true byte total: `fetch_meta_sizes`
reads `size` from every `meta:file:` entry and the apply loop sums it incrementally as
`batch_bytes`. Nothing compared that total with free space, so a plan larger than the volume
produced one `ContentFetchFailed` conflict per file while the rest of the plan was still
attempted — a full disk read as N separate product failures instead of one operator-actionable
error.

## Linked Work Items

- GH-395 — this analysis.
- GH-390 / PR #393 — the memory bounds this branch stacks on; #398 / PR #403 removed the staging
  export that D1's arithmetic was originally sized for.
- `specs/sync-reconciliation.md` § "Disk Preflight" (SYNC-011).

## Current behavior (verified on `main` @ `099e07f`)

| Concept                 | Location                                                 | Behavior                                                                                                                                |
| ----------------------- | -------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------- |
| Plan byte total         | `packages/backend/src/services/share_service.rs:457`     | `fetch_meta_sizes` builds a `HashMap<String, u64>` from every `meta:file:` entry; the apply loop uses it for empty-file detection only. |
| Store growth            | `packages/backend/src/sync/multi_source_download.rs:181` | `fetch_blob_multi_source` fetches into the local store; the store grows by the blob's size, unchecked against free space.               |
| Destination write       | `packages/backend/src/sync/safe_root.rs:257`             | `write_atomic_from_chunks` creates a temp file with `openat(O_CREAT\|O_EXCL)`, streams 256 KiB chunks, renames over the target.         |
| Free-space probing      | `packages/backend/src`                                   | None. `grep -rn "statvfs\|f_bavail" packages/backend/src` returned nothing before this change.                                          |
| Peak copies of one blob | —                                                        | Two: the store's copy and the destination's temp file. The staging export that made it three was deleted by #398.                       |

## Requirements

- **R1** A cycle whose plan cannot fit must fail before the first fetch, with one error naming
  required and available bytes per filesystem.
- **R2** Both the data dir and the mirror root are measured, and their requirements are summed
  when they resolve to the same device.
- **R3** A cycle that fits must behave exactly as it does today.
- **R4** The check must be testable without a mount, without root and without a second volume.
- **R5** An unknown size must not fail a cycle, and the per-file `ENOSPC` path must survive as the
  backstop.
- **R6** No config knob: the preflight is unconditional.

## Decisions taken

- **What is reserved, per filesystem.** Data dir: `plan_total` — a blob already local is not
  re-fetched (`multi_source_download.rs:188` short-circuits on `BlobStatus::Complete`), so the plan
  total is a conservative upper bound. Mirror root: `plan_total` — every planned file's bytes are
  written once into the destination temp file and renamed over the target; an `Update` holds its
  old inode until the rename, but those bytes are already part of current usage rather than of free
  space, and the apply loop is sequential (`apply.rs:113`). Same device: compare `2 × plan_total`
  against `f_bavail`. Separate mounts: compare each against its own.
- **No batch term.** `APPLY_BATCH_BYTE_BUDGET_MIB` bounds destination bytes in flight, not bytes at
  rest: the store keeps every fetched blob for the whole cycle regardless of how the plan is
  batched, so the batch budget does not enter the disk arithmetic.
- **`statvfs` only; no `fallocate`.** Reserving blocks would mean one file per destination, which
  contradicts the temp-file-plus-rename contract and leaves litter behind after a crash; the plan
  can also go stale while the cycle runs. `libc::statvfs` is already reachable — `libc` is a
  dependency and `is_writable_root` (`packages/backend/src/fs/validation.rs:134`) calls it the same
  way.
- **An unknown size is a lower bound, not zero.** A planned path with no `meta:file:` size entry is
  left out of the total; treating it as 0 would let a plan that genuinely does not fit through the
  check. A zero-byte file is a known value and contributes 0.
- **`Rename` counts, `Delete` does not.** A successful rename writes nothing, but a failed rename
  falls back to a write (`apply.rs:283`), so over-reserving is the safe direction.
- **An unmeasurable filesystem does not block the cycle.** A `statvfs` that fails leaves the
  per-file `ENOSPC` backstop in charge rather than turning a probe failure into a cycle failure.
- **Testability without a mount.** `available_bytes` is the only syscall boundary, so `preflight`
  takes the free-bytes lookup as a parameter; `preflight_with_devices` additionally takes the
  `st_dev` lookup, because a shared-filesystem shape cannot be produced without a second mount.

## Verification

- Unit tests in `packages/backend/src/sync/disk_space.rs` drive both shapes over injected closures:
  shared device compared as `2 × plan_total`, separate devices compared individually, an unknown
  size treated as a lower bound, an empty plan touching nothing, and an unmeasurable filesystem
  passing.
- `packages/backend/tests/disk_preflight.rs` drives a real cycle: a plan declaring one petabyte
  fails with the preflight error, the store gains no blob, the mirror root gains no file and no
  temporary file, and no conflict row is recorded; a cycle whose file has no size entry still
  mirrors it.
- `available_bytes` and `device_id` are exercised against a real temp dir so the `statvfs` and
  nearest-existing-ancestor paths are covered.
