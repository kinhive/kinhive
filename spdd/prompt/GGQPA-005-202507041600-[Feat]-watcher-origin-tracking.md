# REASONS Canvas — Watcher Origin Tracking for Bidirectional Sync

| Field       | Value                                                                                                 |
| ----------- | ----------------------------------------------------------------------------------------------------- |
| **Feature** | [User-story-5] Watcher Origin Tracking for Bidirectional Sync                                         |
| **Scope**   | Watcher persists locally-pushed file state into mirror_state to prevent redundant read-sync downloads |
| **Owner**   | Agent                                                                                                 |
| **Status**  | Implemented                                                                                           |
| **Created** | 2025-07-04                                                                                            |

---

## R — Requirements

Source: `spdd/archive/User-story-5/requirements/[User-story-5]watcher-origin-tracking-for-bidirectional-sync.md`

### Acceptance Criteria

- Watcher updates `mirror_state` for local create/update operations after writing to the iroh document.
- Watcher removes `mirror_state` entries for local delete operations after removing from the iroh document.
- `WatcherManager` receives `MirrorStateStore` at construction time and threads it through all write paths.
- No functional behavior change for conflict semantics (still LWW).
- All existing tests pass; the watcher changes are transparent to current test scenarios.

---

## E — Entry Points

| Layer   | File                           | Change                                                                                                                                                                                                              |
| ------- | ------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Watcher | `src/fs/watcher.rs`            | Added `mirror_state: Arc<MirrorStateStore>` to `WatcherManager`; created `WatcherWriteCtx` struct; updated `ingest_file`, `remove_from_doc`, `ingest_single_path`, `full_scan`, `incremental_scan`, `start_watcher` |
| App     | `src/lib.rs`                   | Updated `WatcherManager::new()` call to pass `mirror_state`                                                                                                                                                         |
| Test    | `tests/join_pipeline_tests.rs` | Updated `WatcherManager::new()` call to pass `mirror_state`                                                                                                                                                         |
| Spec    | `specs/watcher-behavior.md`    | Added § Watcher Origin Tracking                                                                                                                                                                                     |
| Spec    | `specs/sync-reconciliation.md` | Updated § Bidirectional Sync with cross-reference                                                                                                                                                                   |

---

## A — Assumptions & Constraints

- `doc.set_bytes()` returns `Result<()>` without the entry hash/timestamp. The watcher must query the entry back via `doc.get_one(Query::single_latest_per_key().key_exact(&key))` to obtain `content_hash()` and `timestamp()`.
- `MirrorStateStore` is already `Arc`-wrapped and thread-safe.
- The watcher and read-sync share the same `MirrorStateStore` instance, providing a single source of truth for what files are already materialized locally.

---

## S — Shape

### WatcherWriteCtx

New struct bundling write-path dependencies to avoid `too_many_arguments` clippy lint:

```rust
struct WatcherWriteCtx<'a> {
    doc: &'a Doc,
    author: &'a AuthorId,
    mirror_state: &'a MirrorStateStore,
    share_id: &'a str,
}
```

### ingest_file flow

1. Compute content hash (BLAKE3) and metadata
2. Write `file:` and `meta:file:` entries via `doc.set_bytes()`
3. Query entry back from doc to get content hash and timestamp
4. Call `mirror_state.upsert_entry()` with `PathKind::Mirrored`

### remove_from_doc flow

1. Delete `file:` and `meta:file:` entries via `doc.del()`
2. Call `mirror_state.delete_entry()`

---

## O — Omissions

- Integration tests verifying mirror_state after watcher ingest (tracked as follow-up).
- Performance benchmarking of the extra `doc.get_one()` query per ingest.

---

## N — Non-Goals

- Changing LWW conflict resolution semantics.
- Making read-sync aware of watcher-pushed entries beyond mirror_state lookup.
- Adding a watcher-specific sync mode or priority system.

---

## S — Safeguards

- `cargo fmt`, `cargo clippy -- -D warnings`, `cargo test` all pass.
- Spec files updated in the same commit as code changes.
- No functional behavior change: bidirectional sync still works identically; the optimization only prevents redundant downloads.
