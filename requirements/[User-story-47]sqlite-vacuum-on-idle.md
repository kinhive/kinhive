# User Story 47: SQLite VACUUM on Idle

## Status

- State: Draft
- Readiness: Design ready
- Priority: Low (maintenance — proactive before database bloat)
- Depends on: Story 23 (event compaction — compaction creates reclaimable space)

## Story

As a backend maintainer,
I want the SQLite database to be vacuumed automatically during idle periods,
so that disk space freed by event compaction and projection cache updates is actually reclaimed.

## Problem

SQLite `DELETE` operations don't shrink the database file — they mark pages as free for reuse. After Story 23 compaction runs, the freed space remains allocated. Over time, this leads to database files significantly larger than their active data.

`VACUUM` reclaims this space by rebuilding the database file, but it's expensive: it copies the entire database, requires exclusive access, and can take seconds to minutes for large databases.

## Design

### Idle Detection

The backend already has a sync loop running every ~6 seconds. Idle detection piggybacks on this:

```rust
struct IdleDetector {
    last_event_at: Instant,
    last_user_request_at: Instant,
    last_vacuum_at: Option<Instant>,
}

fn is_idle(&self) -> bool {
    let since_event = self.last_event_at.elapsed();
    let since_request = self.last_user_request_at.elapsed();
    since_event > IDLE_THRESHOLD && since_request > IDLE_THRESHOLD
}
```

### VACUUM Trigger Conditions

All conditions must be met:

1. **Idle**: No user API requests or domain events for `VACUUM_IDLE_THRESHOLD` (default: 5 minutes)
2. **Cooldown**: Last VACUUM was more than `VACUUM_COOLDOWN_DAYS` ago (default: 7 days)
3. **Space reclaimable**: `PRAGMA freelist_count` > `VACUUM_FREELIST_THRESHOLD` (default: 1000 pages, ~4MB)

### Implementation

- Check conditions in the existing enforcement/maintenance timer (not a new background task)
- Use `PRAGMA freelist_count` to check reclaimable pages before running
- Log VACUUM start/end with duration and space reclaimed
- VACUUM runs in a dedicated connection (not blocking the main connection pool)

### Configuration

| Env Var                      | Default | Description                          |
| ---------------------------- | ------- | ------------------------------------ |
| `VACUUM_IDLE_THRESHOLD_SECS` | 300     | Seconds of idle before eligible      |
| `VACUUM_COOLDOWN_DAYS`       | 7       | Minimum days between VACUUMs         |
| `VACUUM_FREELIST_THRESHOLD`  | 1000    | Minimum free pages before triggering |
| `VACUUM_ENABLED`             | true    | Master toggle                        |

## Acceptance Criteria

- [ ] Idle detection tracks last event emission and last API request timestamps
- [ ] VACUUM only triggers when idle + cooldown + freelist thresholds are met
- [ ] VACUUM is logged with duration and pages reclaimed
- [ ] VACUUM does not block API requests (runs on separate connection)
- [ ] `VACUUM_ENABLED=false` disables automatic VACUUM
- [ ] Integration test: VACUUM runs after idle period with reclaimable space
- [ ] Integration test: VACUUM does not run during active usage
- [ ] Documentation in `packages/backend/README.md`

## Risk Assessment

| Risk                              | Severity | Mitigation                                                              |
| --------------------------------- | -------- | ----------------------------------------------------------------------- |
| VACUUM blocks writes              | Medium   | Run on separate connection; SQLite WAL mode allows concurrent reads     |
| VACUUM on large DB takes too long | Low      | Freelist threshold prevents unnecessary runs; cooldown limits frequency |
| Idle detection false positive     | Low      | Conservative threshold (5 min); no harm in vacuuming slightly early     |

## Scope Out

- `VACUUM INTO` (creates a new file — more complex, less common need)
- Automatic `ANALYZE` (separate concern, could be its own story)
- Database size alerts/monitoring
