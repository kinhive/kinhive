# REASONS Canvas — ES Phase A Completion: Remaining Emission Gaps

| Field       | Value                                                                                                   |
| ----------- | ------------------------------------------------------------------------------------------------------- |
| Canvas ID   | GGQPA-XXX-202605060910-[Canvas]-es-phase-a-completion                                                   |
| Story       | `spdd/archive/User-story-12/requirements/[User-story-12]full-event-sourcing-migration.md` Phase A.4–A.6 |
| Status      | Implemented                                                                                             |
| Norms       | `spdd/template/backend-norms.md`                                                                        |
| Safeguards  | `spdd/template/global-safeguards.md`                                                                    |
| Predecessor | `spdd/prompt/GGQPA-XXX-202605052130-[Canvas]-es-phase-a-emission-gaps.md`                               |

---

## R — Requirement

Three emission gaps remain from Phase A that were identified as refactor
suggestions during code review:

1. **A.4** — `SyncEvent::WatcherStopped` and `SyncEvent::AllStopped` are never
   emitted when `remove_share` stops the watcher.

2. **A.5** — `PeerEvent::GrantCreated` is not emitted in
   `entitlement_claim::process`, even though the grant is upserted immediately
   before the existing `Whitelisted` event is emitted.

3. **A.6** — Cascade paths (`enforce_authorization_once`,
   `tickets::ticket_revoke`) can emit duplicate `ReadSyncStopped` events if
   multiple grants share the same `share_id`. Deduplicate before calling
   `emit()`.

Phase A.7 (`SyncEvent::ProgressUpdated`) is **not** in scope here — it
requires a throttle design decision; see
`spdd/analysis/GGQPA-XXX-202605060900-[Analysis]-sync-progress-event-throttle.md`.

---

## E — Existing Context

- `share_service::remove_share` (L506 in share_service.rs) calls
  `state.watchers.stop_watcher(&share_id)` but emits no sync event.
- `entitlement_claim::process` (protocol/entitlement_claim.rs) calls
  `ticket_store.upsert_peer_grant(...)` and then emits `PeerEvent::Whitelisted`
  inside the `auth.allow` block — the `GrantCreated` peer event is missing.
- `enforce_authorization_once` (peer_service.rs) collects `sync_stopped_shares`
  but does not deduplicate by share_id before pushing to the event list.
- `tickets::ticket_revoke` cascade (handlers/tickets.rs) has the same
  deduplication gap.
- `event_emitter::emit()` is a fire-and-forget async call — it is safe to call
  with deduplicated slices.

---

## A — Approach

All three items are purely additive emit calls or a defensive dedup step.
No behavior change, no new types, no new tables.

### A.4 — WatcherStopped + AllStopped in remove_share

In `share_service::remove_share`, after `state.watchers.stop_watcher(&share_id)`:

```rust
// ── Dual-write: emit sync stop events ────────────────────────────────────
{
    use crate::domain::event_emitter::{emit, sync_event};
    use crate::domain::sync_reducer::SyncEvent;
    let share_id_str = share_id.to_string();
    emit(&state.ticket_store, &[
        sync_event(&share_id_str, SyncEvent::WatcherStopped { share_id: share_id_str.clone() }),
        sync_event(&share_id_str, SyncEvent::AllStopped   { share_id: share_id_str.clone() }),
    ]).await;
}
```

### A.5 — GrantCreated in entitlement_claim::process

In `entitlement_claim::process`, after the successful `upsert_peer_grant` call
and before the `auth.allow` block, emit `PeerEvent::GrantCreated`:

```rust
// ── Dual-write: emit grant created event ─────────────────────────────────
crate::domain::event_emitter::emit_one(
    &self.ticket_store,
    crate::domain::event_emitter::peer_event(
        &remote_node_id,
        crate::domain::peer_reducer::PeerEvent::GrantCreated {
            node_id: remote_node_id.clone(),
            share_id: issued.share_id.clone(),
            capability: capability.to_string(),
            entitlement_id: Some(req.entitlement_id.clone()),
        },
    ),
)
.await;
```

### A.6 — Deduplication in cascade event batches

In `peer_service::enforce_authorization_once` and `handlers/tickets::ticket_revoke`,
deduplicate `sync_stopped_shares` before building the events vec:

```rust
sync_stopped_shares.sort_unstable();
sync_stopped_shares.dedup();
```

Insert those two lines immediately before the `// ── Dual-write:` block in
each cascade section.

---

## S — Structure

Files to modify:

| File                                                 | Change                                              |
| ---------------------------------------------------- | --------------------------------------------------- |
| `packages/backend/src/services/share_service.rs`     | Emit WatcherStopped + AllStopped after stop_watcher |
| `packages/backend/src/protocol/entitlement_claim.rs` | Emit GrantCreated before/after upsert_peer_grant    |
| `packages/backend/src/services/peer_service.rs`      | Dedup sync_stopped_shares before emit               |
| `packages/backend/src/handlers/tickets.rs`           | Dedup sync_stopped_shares before emit               |
| `packages/backend/tests/reducer_tests.rs`            | Extend event_emission_coverage_tests                |

No new modules, no new types, no schema changes.

---

## O — Outcomes

After A.4–A.6:

- `SyncEvent::WatcherStopped` and `AllStopped` appear in every share removal
  stream — `load_stream("sync:<id>")` gives a complete start/stop lifecycle.
- `PeerEvent::GrantCreated` appears in the owner-side stream when a foreign
  joiner claims an entitlement — the peer stream is now complete for both local
  joins (join_pipeline) and foreign joins (entitlement_claim).
- Cascade event batches are free of duplicate `ReadSyncStopped` entries, making
  replay deterministic.
- All Phase A acceptance criteria (A.4–A.6) are met.

---

## N — Norms Compliance

- Module boundaries preserved (sync in services, protocol in protocol/).
- Dual-write pattern maintained — non-fatal, no new critical write path.
- Dedup is defensive only and has no observable effect if there are no
  duplicates.
- All tests must pass: `cargo fmt`, `cargo clippy -D warnings`, `cargo test`.

---

## S — Safeguards

- `SyncEvent::WatcherStopped` emission is unconditional on `stop_watcher` — if
  the watcher was never started, the event is emitted anyway. This is consistent
  with the existing dual-write pattern (events reflect intent, not guaranteed
  side effects). The sync reducer handles `WatcherStopped` from `Idle` state
  gracefully (no-op).
- `PeerEvent::GrantCreated` in entitlement_claim is emitted unconditionally
  after successful `upsert_peer_grant`. If `auth.allow` subsequently fails to
  parse the node id, `Whitelisted` is not emitted but `GrantCreated` was — this
  is an acceptable partial state (grant exists, whitelist failed).
- Dedup is order-preserving on the first occurrence; `sort_unstable + dedup`
  changes order but the event log has no ordering requirement within a single
  batch.

---

## Test Plan

Extend `event_emission_coverage_tests` in `tests/reducer_tests.rs`:

```rust
// A.4: verify WatcherStopped + AllStopped event construction
fn watcher_stopped_event_has_correct_type() { ... }
fn all_stopped_event_has_correct_type()     { ... }

// A.5: verify GrantCreated event construction for foreign claim context
fn grant_created_for_foreign_claim_has_correct_stream_and_type() { ... }

// A.6: verify dedup logic (unit test of the sort+dedup step)
fn cascade_dedup_removes_duplicate_share_ids() { ... }
```
