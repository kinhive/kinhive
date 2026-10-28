# Analysis — Sync Progress Event Throttle Design

| Field  | Value                                                                                               |
| ------ | --------------------------------------------------------------------------------------------------- |
| ID     | GGQPA-XXX-202605060900-[Analysis]-sync-progress-event-throttle                                      |
| Story  | `spdd/archive/User-story-12/requirements/[User-story-12]full-event-sourcing-migration.md` Phase A.7 |
| Status | Decision recorded — ready for implementation                                                        |
| Author | Copilot                                                                                             |

---

## Problem

`sync_read_mirror_once` calls `read_sync.set_progress()` at multiple points
during every sync cycle (discovering local state → per-file processing →
completion). A read-sync of 10 000 files could call `set_progress` tens of
thousands of times across multiple cycles.

Emitting `SyncEvent::ProgressUpdated` on every call would:

- Write O(files × cycles) rows to `events` table per share
- Make the event log unusable as an audit stream
- Blow through the memory budget for the event table

We need a throttle that keeps the event log meaningful without being noisy.

---

## Call Sites in `sync_read_mirror_once`

| #   | Location (share_service.rs) | Stage             | Has item count? |
| --- | --------------------------- | ----------------- | --------------- |
| 1   | ~L105                       | discovering-local | No (0/None)     |
| 2   | ~L150                       | per-file inline   | Yes             |
| 3   | ~L235                       | per-file inline   | Yes             |
| 4   | ~L336                       | mid-cycle         | Yes             |
| 5   | ~L361                       | completion        | Yes             |
| 6   | ~L397                       | error             | No              |

Only call sites 2–5 carry meaningful `processed_items / total_items` ratios
and are candidates for throttled emission.

---

## Options Evaluated

### Option A — Percentage threshold (emit every 5%)

**Mechanism**: Track `last_emitted_pct: f64` per share stream. Emit only when
`(processed / total) - last_emitted_pct >= 0.05`.

**Pros**: Predictable event count (≤ 20 events per sync cycle per share).  
**Cons**: Requires mutable per-stream state in `ReadSyncManager` or a new
`SyncProgressTracker` struct. Adds state to an otherwise stateless helper.

### Option B — Time-based throttle (emit at most once per N seconds)

**Mechanism**: Track `last_emit_time: Instant` per share. Emit only if
`elapsed >= Duration::from_secs(5)`. Always emit on completion.

**Pros**: Simple to implement alongside the existing `set_progress` pattern.  
**Cons**: May skip progress entirely for fast syncs. A 2-second sync of 1 000
files would emit 0 progress events.

### Option C — Count-based throttle (emit every N files)

**Mechanism**: Emit when `processed_items % N == 0 || processed_items == total_items`.

**Pros**: No time dependency, deterministic.  
**Cons**: For small syncs N files may never be reached. For large syncs with
N=100, still 100 events per cycle for a 10 000-file share.

### Option D — Emit only on completion + error

**Mechanism**: Only emit `ProgressUpdated` at the `set_progress("complete")`
and `set_progress("error")` sites. Equivalent to a coarser lifecycle marker.

**Pros**: Minimal noise, simplest implementation, no new state.  
**Cons**: Loses intermediate progress visibility in the event stream. Phase B
projection caches can't show in-progress sync to the UI via events.

### Option E — Hybrid: percentage + always emit completion/error

**Mechanism**: Option A for intermediate progress; always emit on
completion/error regardless of threshold.

**Pros**: Balances visibility and noise. Completion events are always present
for replay.  
**Cons**: Still requires per-stream mutable throttle state.

---

## Decision

Emit `SyncEvent::ProgressUpdated` when progress crosses each **0.05%**
increment, capped at **at most once per second** per share stream.

This supersedes the earlier recommendation of Option E (10% threshold with a
2 s cooldown). The project explicitly prefers finer-grained progress visibility
while still bounding event-log growth with a time-based cap.

Implementation sketch:

```rust
struct ProgressThrottle {
    last_emitted_pct: f64,
    last_emit_time: Instant,
}

impl ProgressThrottle {
    fn should_emit(&mut self, processed: u64, total: u64, force: bool) -> bool {
        if force { return true; } // completion or error
        if total == 0 { return false; }
        let pct = processed as f64 / total as f64;
        let elapsed = self.last_emit_time.elapsed().as_secs_f64();
        if pct - self.last_emitted_pct >= 0.0005 && elapsed >= 1.0 {
            self.last_emitted_pct = pct;
            self.last_emit_time = Instant::now();
            true
        } else {
            false
        }
    }
}
```

Store `ProgressThrottle` in `ReadSyncManager` keyed by `share_id` (or pass it
down into `sync_read_mirror_once`). Pass `force = true` at completion/error.

---

## Decision Gate Resolution

Resolved choices for Phase A.7:

1. **Throttle location**: keep per-share throttle state where it can persist
   across sync progress updates, preferably in `ReadSyncManager` unless the
   implementation proves a task-local handle is simpler without losing the
   one-second cap.

2. **Threshold values**: **0.05% progress increments, one-second minimum
   interval per share stream**.

3. **Completion/error exception**: no separate always-emit exception was chosen
   in the decision gate. Implementation should follow the 0.05% + one-second
   policy unless a later requirement explicitly changes completion/error
   semantics.

4. **WatcherStopped scope**: Phase A.4 has already been implemented, so A.7 is
   no longer blocked on stop-event lifecycle coverage.

---

## Prerequisites

- Phase A.4 (WatcherStopped/AllStopped) — required for clean event stream
- Phase A.5 (GrantCreated in claim) — independent, can be done in parallel
- Phase A.6 (dedup) — independent, should be done before A.7 to avoid
  duplicate progress events in edge cases

---

## References

- `packages/backend/src/services/share_service.rs` — `sync_read_mirror_once`
- `packages/backend/src/sync/progress.rs` — `ReadSyncManager`, `set_progress`
- `packages/backend/src/domain/sync_reducer.rs` — `SyncEvent::ProgressUpdated`
- `spdd/archive/User-story-12/requirements/[User-story-12]full-event-sourcing-migration.md` Phase A.7
