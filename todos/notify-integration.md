# TODO: Migrate to `notify` crate for OS-native filesystem watching

## Current approach
- **File**: `packages/backend/src/watcher.rs`
- **Method**: Polling with `walkdir::WalkDir` every 2 seconds
- **Performance**: Full filesystem tree scan per interval
- **Latency**: ~2s delay before detecting changes

## Why migrate
1. **Latency**: Reduce from ~2s to ~100ms with event-driven detection
2. **Efficiency**: CPU-free when idle (OS events only on change)
3. **Scalability**: Handle 1000+ file trees without scan tax
4. **OS native**: Use inotify (Linux), FSEvents (macOS), ReadDirectoryChangesW (Windows)

## Implementation plan

### Phase 1: Setup (1-2 hours)
- [ ] Add `notify = "6.1"` to `Cargo.toml` under `[dependencies]`
- [ ] Create `packages/backend/src/fs/notify_adapter.rs`
- [ ] Implement `NotifyFileWatcher` wrapping `notify::Watcher`
- [ ] Add backpressure/debouncing to coalesce rapid events

### Phase 2: Integration (2-3 hours)
- [ ] Update `packages/backend/src/fs/watcher.rs` (post-modularization)
- [ ] Replace `walkdir` loop with `notify::Watcher::watch()`
- [ ] Feed detected changes into existing `iroh docs` sync flow
- [ ] Keep same `WatcherManager` public API for backward compatibility

### Phase 3: Testing (1-2 hours)
- [ ] Unit test debouncing logic (rapid file writes coalesced)
- [ ] Integration test: create/modify/delete files detected within 500ms
- [ ] Verify no behavior change vs polling implementation

## Key decisions
- **Debouncing**: Use 500ms delay to coalesce rapid editor writes
- **Recursion**: Watch root recursively; recursive globs not needed
- **Errors**: On watch setup fail, fall back to polling (graceful degradation)

## Blocked by
- Modularization Phase 1 (`sync/` + `fs/` modules must exist)
- No other blockers

## Resources
- https://docs.rs/notify/
- https://github.com/notify-rs/notify/blob/main/examples/debounce.rs
- Previous observation: `test_search_ui.spec.ts` shouldn't be affected (server-side only)
