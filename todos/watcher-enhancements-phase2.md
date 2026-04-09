# Watcher Enhancements Phase 2

**Purpose**: Comprehensive hardening of the OS-native watcher + polling fallback to ensure production readiness.

**Session context**: Resolving 10 improvement areas identified after Phase 1 (incremental polling, 0-byte sentinel encoding).

---

## Clarification & Design Notes

### Debounce Empty Batch Behavior
- **Question**: What's the difference between emitting vs. not emitting empty batches?
- **Answer**: If a debounce window closes with zero events, we have two choices:
  1. **Emit empty batch**: Ingest task receives a `FileChange` with no paths → processes doc with no file updates. Overhead: extra async/lock cycles.
  2. **Never emit**: Debounce loop stays silent if no events arrived. Ingest task proceeds unaware. **User preference**: Never emit empty batches (simpler, no overhead).

### File Move/Rename Detection
- **User note**: May rely on Iroh blake content hashes for equivalence.
- **Design decision**: Implement both:
  - **Debounce level**: Detect `Removed(path_A)` + `Created(path_B)` within same window if content-equivalent (metadata matching) → emit single `Rename` event.
  - **Fallback**: At ingest level, if same file has both `file:*` path keys in doc → recognize as rename via hash equivalence.

### mtime Solution Cross-Platform
- **Integration test approach**: Use `tempfile` crate with TempDir; write/modify files; verify mtime changes.
- **Known limitation**: macOS timestamps are seconds-resolution. Document and test.
- **CI strategy**: Run tests on Linux; add comments noting untested behavior on macOS/Windows.

### Low-Priority Threads
- **Linux**: Use `libc::setpriority(PRIO_PROCESS, pid, nice_level)` to reduce CPU contention.
- **macOS/Windows**: Defer to future; document placeholder; ensure code compiles without implementation.

### Polling Backoff with No Overlap
- **Tracking**: Add `last_scan_time: Option<Instant>` to task state; only invoke `incremental_scan` if previous completed.
- **Exponential backoff**: 2s → 4s → 8s → 16s → 30s (max).
- **Reset**: Backoff resets to 2s on first detected change.

### Structured Logging Macros
- **Approach**: Create a simple `log_watcher!` macro that prepends doc_id + context.
- **Defer deep tracing/OpenTelemetry** to future session (noted by user).

### Recommended Default Values

| Setting | Default | Recommended Range | Why |
|---|---:|---:|---|
| `WATCHER_DEBOUNCE_TIME_MS` | 500 | 200–1000 | 500 ms absorbs editor burst writes and rename storms while keeping sync latency low. |
| `WATCHER_DEBOUNCE_MAX_EVENTS` | 100 | 32–500 | Flush-by-count prevents unbounded queue growth during bulk copies. |
| `WATCHER_POLL_MIN_SECS` | 2 | 1–5 | 2 s keeps fallback responsive without constant disk churn. |
| `WATCHER_POLL_MAX_SECS` | 30 | 15–120 | Large idle backoff cuts background pressure on huge trees. |
| `WATCHER_POLL_BACKOFF_FACTOR` | 2 | 2–3 | Exponential backoff reaches idle steady-state quickly. |
| `WATCHER_CACHE_MAX_FILES_PER_DIR` | 5000 | 1000–20000 | Caps per-dir index size for very wide folders. |
| `WATCHER_CACHE_MAX_PATH_BYTES_PER_DIR` | 524288 | 131072–2097152 | Hard memory cap to avoid pathological path-vector growth. |
| `WATCHER_PHASE2_PARALLELISM` | 8 | 4–16 (max 32) | 8 is conservative for HDD/VM/NFS; 16 suits fast local SSD. |
| `WATCHER_LINUX_NICE_LEVEL` | 10 | 5–15 | Keeps polling work lower-priority than interactive user workloads. |

#### Cache Capacity Estimate

- At `WATCHER_CACHE_MAX_PATH_BYTES_PER_DIR=524288` (512 KiB), worst-case path storage is ~0.5 MiB per cached directory.
- A 256 MiB watcher cache budget can therefore hold roughly:
  - `256 / 0.5 = 512` worst-case cached directories (plus allocator overhead), or
  - significantly more in normal trees where path payload per directory is well below the cap.

---

## Implementation Plan (10 Subtasks)

### 1. Debounce enhancement: time OR count threshold
- [ ] Add new `FileChangeCollector` struct to hold `Vec<FileChange>` + deadline + event count.
- [ ] Modify `notify_adapter.rs` `start_debounced_watcher` to accept optional `max_events: Option<usize>`.
- [ ] Emit immediately if: deadline reached OR event count ≥ max_events (whichever first).
- [ ] Never emit empty batches (if no events collected within window, skip emission).
- [ ] Environment variables: `WATCHER_DEBOUNCE_TIME_MS` (default 500), `WATCHER_DEBOUNCE_MAX_EVENTS` (default 100).
- [ ] Wire config into `WatcherManager::start_watcher`.
- [ ] Test: verify collection emission on both triggers.

**Files**: `notify_adapter.rs`, `watcher.rs`, `lib.rs` (config load).

---

### 2. File move/rename detection
- [ ] In debounce loop: track `Removed` events as (path, deadline).
- [ ] On `Created`: check for recent `Removed` within same debounce window.
- [ ] If found: emit single `FileChange { path: created, kind: Moved }` instead of separate events.
- [ ] Add `FileChangeKind::Moved` variant.
- [ ] At ingest side: on `Moved`, read old rel_path from `moved_from` logic (or rely on Iroh hash dedup).
- [ ] Test: editor open→save (typical Moved pattern), OS rename commands.

**Files**: `notify_adapter.rs`, `watcher.rs`.

---

### 3. Test hooks (post-copilot or nothing)
- [ ] Decision: check if `.github/scripts/` exists; if yes, create `post-test.sh` (invoked manually or by CI).
- [ ] Alternatively: document recommended workflow in `README.md` and leave for user.
- [ ] **No automated hook yet** — document pattern for future integration.

**Files**: `README.md` (doc), optionally `.github/scripts/post-test.sh`.

---

### 4. mtime solution cross-platform validation
- [ ] Add integration test in `tests/e2e_sync.rs`:
  - Create temp file with initial mtime.
  - Sleep 1 second, modify (or touch) file.
  - Assert mtime changed.
  - Verify watcher picks up the change (file re-read).
- [ ] Test on Linux in CI.
- [ ] Add doc comment in `incremental_scan` explaining mtime semantics and macOS caveat.

**Files**: `tests/e2e_sync.rs`, `watcher.rs` (doc comment).

---

### 5. Low-priority scan threads (Linux + doc for others)
- [ ] Create `fn set_low_priority()` in `watcher.rs`:
  - On Linux: `libc::setpriority(PRIO_PROCESS, 0, 10)` (or configurable).
  - On macOS/Windows: log `// TODO: Implement low-priority scheduling` (compile but no-op).
- [ ] Call `set_low_priority()` at start of polling task.
- [ ] Test: Linux only; verify process nice ≥ 10 after spawn.
- [ ] Add feature flag or build-time cfg for Linux-only code (optional, but good practice).

**Files**: `watcher.rs`.

---

### 6. Polling interval backoff (exponential, no overlaps)
- [ ] Track `last_scan_started: Option<Instant>` and `scan_in_progress: bool` in polling task state.
- [ ] Before each interval tick, check `scan_in_progress`; if true, skip this tick.
- [ ] Log **warning** when skipping (indicates scan took longer than backoff interval).
- [ ] On tick: set `scan_in_progress = true`, invoke `incremental_scan`.
- [ ] On completion: set `scan_in_progress = false`, record `last_scan_started`.
- [ ] Compute next interval: if changes detected → reset to 2s, else multiply by 2 (max 30s).
- [ ] Test: verify backoff behavior; simulate no-change scenario; verify overlap prevention.

**Files**: `watcher.rs` (polling task).

---

### 7. CachedDir size limit
- [ ] Add fields to `CachedDir`: `direct_files_bytes: usize` (sum of path string lengths).
- [ ] Constants: `MAX_FILES_PER_DIR = 5000`, `MAX_PATH_BYTES_PER_DIR = 500 * 1024` (500 KB).
- [ ] In `incremental_scan` Phase 1: after populating `direct_files`, check both limits.
- [ ] If either exceeded: **prune oldest entries** from `direct_files` to fit within limits.
- [ ] Log warning **once per scan** (track `warned_dirs: HashSet` within `incremental_scan`).

**Files**: `watcher.rs`.

---

### 8. Limited phase 2 parallelism
- [ ] Phase 2 currently does sequential `fs::metadata` for all tracked files.
- [ ] Refactor: collect batches of 16-32 paths; use `futures::stream::FuturesUnordered` to stat in parallel.
- [ ] Limit concurrency: `tokio::sync::Semaphore` with permit count = 16.
- [ ] Test: verify faster completion on large file counts; verify no resource exhaustion.

**Files**: `watcher.rs` (Phase 2 of `incremental_scan`).

---

### 9. Structured logging with macros
- [ ] Create `src/fs/watcher_log.rs` macro module (or inline in `watcher.rs`):
  ```rust
  macro_rules! watcher_log {
      ($level:expr, $doc_id:expr, $msg:expr) => {
          eprintln!("[WatcherManager:{}] {}", $doc_id, $msg);
      };
  }
  ```
- [ ] Replace all `eprintln!("[WatcherManager]...")` calls with `watcher_log!`.
- [ ] Also support `watcher_log!(debug, doc_id, format!(...))` for dynamic messages.
- [ ] Test: log output consistency; verify doc_id appears in all messages.

**Files**: `watcher.rs`.

---

### 10. Clippy fixes
- [ ] Run `cargo clippy -p backend-rs -- -D warnings` to identify all warnings.
- [ ] Categorize: legitimate improvements vs. false positives.
- [ ] Fix legitimate issues; add `#[allow(...)]` comments for false positives with justification.
- [ ] Re-run to confirm clean.

**Files**: `watcher.rs`, `lib.rs`, `notify_adapter.rs`, others as needed.

---

## Testing Strategy

After each major chunk (typically 2-3 subtasks), run:
```bash
cargo test -p backend-rs 2>&1
```

Critical e2e tests to verify:
- `e2e_sync.rs::zero_byte_file_syncs_to_reader` — must still pass
- All 9 existing e2e tests — regression check

Cross-browser/cross-platform testing (CI):
- Linux (full): all features including low-priority scheduling
- macOS (informational): verify compile but no low-priority ops
- Windows (informational): same as macOS

---

## Refactor Suggestions (post-completion)

1. **Debounce collection generalization**: Extract `FileChangeCollector` into reusable crate for other apps.
2. **Metrics/instrumentation**: Replace `watcher_log!` macro placeholders with `tracing` crate spans (future session).
3. **Configuration file**: Move env-var-based config to `watcher.toml` or YAML for easier mgmt.
4. **Filesystem abstraction tests**: Parameterize tests over `RealFilesystem` vs. `MockFilesystem` traits.

---

## Success Criteria

- ✅ All 91 existing tests still pass
- ✅ New e2e tests added for mtime validation + backoff behavior
- ✅ Clippy clean (zero warnings in strict mode)
- ✅ Structured logs appear in stderr with consistent doc_id prefix
- ✅ Polling backoff verified non-overlapping (logs show increasing intervals until change detected)
- ✅ No segfaults or panics on macOS/Windows (even if low-priority scheduling disabled)
- ✅ Phase 2 parallelism measurably faster on large file trees (log timestamps)

