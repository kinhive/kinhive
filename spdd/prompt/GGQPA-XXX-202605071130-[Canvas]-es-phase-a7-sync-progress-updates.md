# REASONS Canvas — ES Phase A.7: Sync ProgressUpdated Throttle

| Field       | Value                                                                                               |
| ----------- | --------------------------------------------------------------------------------------------------- |
| Canvas ID   | GGQPA-XXX-202605071130-[Canvas]-es-phase-a7-sync-progress-updates                                   |
| Story       | `spdd/archive/User-story-12/requirements/[User-story-12]full-event-sourcing-migration.md` Phase A.7 |
| Status      | Implemented                                                                                         |
| Norms       | `spdd/template/backend-norms.md`                                                                    |
| Safeguards  | `spdd/template/global-safeguards.md`                                                                |
| Predecessor | `spdd/analysis/GGQPA-XXX-202605060900-[Analysis]-sync-progress-event-throttle.md`                   |

---

## R — Requirement

Append `DomainEvent::Sync(SyncEvent::ProgressUpdated)` during read-mirror sync when
`processed_items / total_items` crosses 0.05% increments, but never more than once
per second for a given share stream. Do not emit when the total is absent or zero.
Preserve the existing UI progress throttle and keep the event log bounded during
large or repeated sync cycles.

---

## E — Existing Context

- `src/services/share_service.rs` already updates read-sync UI progress at the
  discovery, manifest, apply, and completion phases.
- `src/sync/progress.rs` contains a `ProgressThrottle` that is intentionally UI-only
  and time-based (750 ms).
- `src/domain/event_emitter.rs` already appends sync events and refreshes
  projection caches.
- The Phase A.7 decision record requires per-share throttle state, a ratio step of
  `0.0005`, and a one-second minimum interval.

---

## A — Approach

1. Add a separate per-share `SyncEventProgressThrottle` map to `ReadSyncManager`.
2. Keep the UI `ProgressThrottle` unchanged for HTTP/API progress snapshots.
3. In `sync_read_mirror_once`, compute `total_items` from the reconciliation plan,
   keep it on applying/completed progress snapshots, and evaluate the event gate on
   each processed item.
4. Emit `SyncEvent::ProgressUpdated { share_id, processed_items, total_items }`
   through `emit_one()` only when the gate opens.
5. Reset the ratio gate when a new sync cycle drops from a larger ratio back to a
   smaller one, while preserving the one-second per-share cooldown.

---

## S — Safeguards

- No event emission for `None` or `0` totals.
- No changes to SQLite persistence boundaries or reducer contracts.
- No completion/error override to the cooldown; the gate follows the recorded
  Phase A.7 decision exactly.

---

## O — Outcomes

- Long read-sync runs now produce a bounded progress event stream.
- Event payloads carry `share_id`, `processed_items`, and `total_items` for replay
  and observability.
- Repeated sync cycles can emit progress again after reset instead of being pinned
  behind the prior cycle's last ratio.

---

## N — New Verification

- Unit tests in `src/sync/progress.rs` cover first-threshold emission, one-second
  cooldown behavior, reset-on-new-cycle behavior, and zero/missing totals.
- `tests/reducer_tests.rs` verifies `SyncProgressUpdated` stream/type mapping and
  serialized payload fields.

---

## S — Status

Phase A.7 is ready for dashboard regeneration with an implemented canvas and story
acceptance updates.
