# Concurrency audit: ReadSyncManager / WatcherManager / activity_store / claim locks

Repo: `<data-dir>/home/kinhive` (HEAD, read-only). Paths relative to `packages/backend/src/`.

## 1. Lock inventory and ordering (summary)

| Lock                                                                    | Defined                                             | Held across `.await`?                                                               | Nested with                                                                    |
| ----------------------------------------------------------------------- | --------------------------------------------------- | ----------------------------------------------------------------------------------- | ------------------------------------------------------------------------------ |
| `ReadSyncManager.tasks` / `.progress` / `.event_progress` (tokio Mutex) | `sync/progress.rs:49-56`                            | No (each method takes exactly one, short)                                           | none                                                                           |
| `WatcherManager.watchers` (tokio Mutex)                                 | `fs/watcher.rs:424-429`                             | **Yes**: `create_dir_all().await` + blocking notify setup (`fs/watcher.rs:482-505`) | none                                                                           |
| `AppState.activity_store` (tokio Mutex)                                 | `lib.rs:117`, used only `lib.rs:265,272`            | No                                                                                  | none                                                                           |
| `claim_locks` map + per-ticket `Mutex<()>`                              | `protocol/entitlement_claim.rs:103,130-137,164-165` | Per-ticket guard held across SQLite awaits (intended)                               | map lock released before ticket lock is taken (guard dies inside `claim_lock`) |

**Verdict on deadlocks:** no lock-ordering cycle exists at HEAD. Nothing acquires two of these locks at once: `record_activity` (lib.rs:258-268) takes only `activity_store`; `EntitlementClaimHandler` has no `AppState` and never touches `activity_store`; ReadSyncManager methods never nest their three mutexes. Invariant to keep: **L1 — never hold `activity_store`, `watchers`, `tasks`, or a claim guard while acquiring another of these.** The real problems are races and lifecycle leaks, below.

## 2. Findings (ranked)

### R1 (High) — Zombie watcher entry blocks restart forever

`fs/watcher.rs:532-537`:

```rust
let Ok(doc) = open_doc(&docs_for_task, doc_id).await else { return; };
let Ok(author) = resolve_author(&ms_for_task, &doc_id.to_string()).await else { return; };
```

If the ingest task exits (these early returns, or `event_rx` closing), the debounce task then exits too (`fs/notify_adapter.rs` send fails → `return`), but the `watchers` map entry stays (`fs/watcher.rs:651`). Then `has_watcher()` (`:468-470`) returns `true` and `start_watcher()` short-circuits (`:482-485`, returns `WatcherStartup::ready()`), so the share is silently never watched again until process restart. Note `readiness` was already sent `Ok` before these returns (`:530`), so the caller also proceeds as healthy.

**Invariant W1:** a `watchers` entry exists ⇔ at least one of its handles is not finished. Prune finished entries in `start_watcher`/`has_watcher`/`active_watcher_count`.

### R2 (High) — `start_or_replace` lets old and new sync loops overlap

`sync/progress.rs:151-155`:

```rust
if let Some(handle) = tasks.remove(&doc_id) { handle.abort(); }
tasks.insert(doc_id, tokio::spawn(task));
```

`JoinHandle::abort()` is cooperative: the old task stops only at its next yield point, and if it is currently polled on another worker thread it keeps running. The new task starts immediately, so two `sync_read_mirror_once` (`services/share_service.rs:819-821`) can write the same mirror root concurrently.

**Invariant S1:** at most one sync loop per `doc_id` is _executing_ at any time — the replacement must await termination of the predecessor (without holding `tasks`).

### R3 (Medium) — Shutdown aborts but never joins (`stop_all`, `close`)

`lib.rs:278-286` aborts three handles and calls `read_sync.stop_all()` / `watchers.stop_all()`, which only `abort()` (`sync/progress.rs:159-164`, `fs/watcher.rs:668-676`). Then `iroh_router.shutdown()` and `endpoint.close()` run while aborted tasks may still be mid-poll (mid file write / doc `set_bytes`), and the runtime is torn down when `main` returns (`lib.rs:777-779`). Effects: half-written mirror files, doc writes racing against endpoint close, spurious error logs.

**Invariant S2:** after `ServerHandles::close()` returns, no ReadSync/Watcher/background task is running — drain under lock, abort, release lock, then `await` handles (bounded timeout).

### R4 (Medium) — Start/stop TOCTOU between `start_bidirectional_sync` and `remove_share`

`services/share_service.rs:849-889`: watcher start → `wait_initial_scan(...)` (up to `initial_scan_timeout`) → `start_read_sync_background` (`:888`). `remove_share` calls `stop_watcher` + `stop_doc` (`:983-984`) with no coordination. If removal lands during the initial-scan wait, `stop_doc` finds nothing, then the read-sync loop is spawned **after** removal. For an owned share `is_share_still_authorized` (`:804`) may keep it alive indefinitely. Same pattern for revoke paths (`handlers/tickets.rs:134-136`, `services/peer_service.rs:125-127,215-216,464-466`) racing a concurrent join.

**Invariant S3:** start of a sync/watcher for `doc_id` must be linearizable with stop of `doc_id` — e.g. a per-doc generation/“stopped” tombstone checked under the `tasks` lock in `start_or_replace`, or a per-share lifecycle lock spanning the whole start sequence. (Not patched — requires a design choice; see Remaining.)

### R5 (Medium) — `watchers` lock held across I/O and blocking OS calls

`fs/watcher.rs:482-505`: lock taken at `:482`, then `tokio::fs::create_dir_all(&root_path).await` (`:488`) and synchronous `notify_adapter::start_debounced_watcher` (recursive inotify registration, `notify_adapter.rs:290-293`) run under it. A large tree / slow FS stalls `has_watcher`, `stop_watcher`, `stop_all` (shutdown) and blocks a runtime worker. Not a deadlock, but a shutdown-latency/priority-inversion hazard.

**Invariant W2:** no filesystem I/O or blocking syscalls while holding `watchers`; reserve the slot, release, set up, re-lock to insert (or abort on lost race).

### R6 (Low) — Finished handles linger in `ReadSyncManager.tasks`

The loop self-stops with `break` (`services/share_service.rs:804-815`) but its handle stays in `tasks`. Harmless for correctness today (`stop_doc` returns `true` for a dead task), but misleads any future "is syncing" query. Fold into S1 pruning.

### R7 (Low) — `claim_locks` map grows unbounded

`protocol/entitlement_claim.rs:130-137` inserts per ticket id and nothing ever removes. Memory leak proportional to tickets ever claimed. Ordering itself is correct (map guard is a temporary dropped before `ticket_lock.lock().await` at `:165`; key `issued_ticket_id` is re-validated under the lock at `:167-178`).

**Invariant C1:** remove the entry when `Arc::strong_count == 1` after the guard is dropped (or use a weak map). Not patched (cosmetic vs. risk).

### R8 (Info) — Revocation stops read-sync but not the watcher

Revoke paths call only `read_sync.stop_doc` (`handlers/tickets.rs:136`, `services/peer_service.rs:127,216,466`), whereas `remove_share` stops both (`share_service.rs:983-984`). Likely intended (write-side watcher on own share), but worth an explicit spec statement.

## 3. Patch

A patch sketch (not applied, not compiled) implements:

- S1/R6: `start_or_replace` chains the new task behind `old.await` after abort; no lock held across await.
- S2: `ReadSyncManager::stop_all` and `WatcherManager::stop_all` drain under lock, abort, then join with a 5 s bound outside the lock.
- W1: `start_watcher`/`has_watcher` prune entries whose handles are all finished.

## Remaining (not done in this time box)

- R4 linearizable start/stop (needs per-share lifecycle lock or generation counter + tests).
- R5 restructuring of `start_watcher` to do I/O outside the lock.
- R7 claim-lock eviction.
- Verify whether any detached `tokio::spawn` can call `start_bidirectional_sync` after `close()` begins (HTTP is drained first at `lib.rs:766-776`, but iroh-router-originated paths were not traced).
- Compile + add tests (`tokio::test` with paused time) for S1/S2/W1.
