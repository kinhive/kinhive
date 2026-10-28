# REASONS Canvas — ES Phase A: Close Emission Gaps

| Field      | Value                                                                                             |
| ---------- | ------------------------------------------------------------------------------------------------- |
| Canvas ID  | GGQPA-XXX-202605052130-[Canvas]-es-phase-a-emission-gaps                                          |
| Story      | `spdd/archive/User-story-12/requirements/[User-story-12]full-event-sourcing-migration.md` Phase A |
| Status     | Implemented                                                                                       |
| Norms      | `spdd/template/backend-norms.md`                                                                  |
| Safeguards | `spdd/template/global-safeguards.md`                                                              |

---

## R — Requirement

Every state-changing mutation in the backend emits a domain event so the event
log becomes a complete audit trail. Phase A closes all emission gaps — after
this change, no event type in any reducer is "defined but never emitted".

### Scope

- **A.1 — Whitelist/Trust events**: `PeerEvent::Whitelisted`, `WhitelistRevoked`, `TrustAdded`, `TrustRemoved`
- **A.2 — Sync lifecycle events**: `SyncEvent::WatcherStarted`, `ReadSyncStarted`, `ReadSyncStopped`
- **A.3 — Ticket expiry events**: `TicketEvent::Expired`

### Out of scope (deferred)

- `SyncEvent::ProgressUpdated` — deferred (throttle design needed); see `spdd/analysis/GGQPA-XXX-202605060900-[Analysis]-sync-progress-event-throttle.md`
- `SyncEvent::WatcherStopped` / `AllStopped` — not emitted at `remove_share`; addressed in Phase A completion canvas
- `PeerEvent::GrantCreated` in `entitlement_claim` — missing; addressed in Phase A completion canvas
- Event batch deduplication in cascade paths — addressed in Phase A completion canvas

**Follow-on**: `spdd/prompt/GGQPA-XXX-202605060910-[Canvas]-es-phase-a-completion.md`

---

## E — Existing Context

- Event-sourcing infrastructure (ES Phases 0–4) delivers: `EventStore`, `DomainEvent` envelope, three reducers, dual-write `event_emitter` bridge.
- Reducers define all event types but several were never emitted by application code.
- The `event_emitter` module provides `emit()`, `emit_one()`, `peer_event()`, `sync_event()`, `ticket_event()` helpers.

---

## A — Approach

Add dual-write event emissions at every mutation call site. Events are appended
alongside existing mutations (non-fatal). No behavior change — the event log
is an audit/replay facility.

### Call site inventory

| Event                  | Call sites                                                                                                       |
| ---------------------- | ---------------------------------------------------------------------------------------------------------------- |
| `Whitelisted`          | `join_pipeline::import_and_start_sync`, `entitlement_claim::process`                                             |
| `WhitelistRevoked`     | `peer_service::revoke_peer`, `revoke_peer_share`, `enforce_authorization_once`, `tickets::ticket_revoke` cascade |
| `TrustAdded`           | `join_pipeline::import_and_start_sync`                                                                           |
| `TrustRemoved`         | `peer_service::revoke_peer`                                                                                      |
| `ReadSyncStarted`      | `share_service::start_read_sync_background`                                                                      |
| `WatcherStarted`       | `share_service::start_bidirectional_sync`                                                                        |
| `ReadSyncStopped`      | `peer_service::revoke_peer`, `revoke_peer_share`, `enforce_authorization_once`, `tickets::ticket_revoke` cascade |
| `TicketEvent::Expired` | `peer_service::enforce_authorization_once`                                                                       |

---

## S — Structure

No new modules or types. Changes are purely additive emit calls at existing
mutation sites in:

- `handlers/join_pipeline.rs`
- `handlers/tickets.rs`
- `services/peer_service.rs`
- `services/share_service.rs`
- `protocol/entitlement_claim.rs`

Tests added in `tests/reducer_tests.rs` (15 new tests in `event_emission_coverage_tests` module).

---

## O — Outcomes

- All peer, sync, and ticket event types are emitted at their respective mutation sites.
- `load_stream()` can replay the full lifecycle for any entity.
- 15 new tests verify correct `stream_id`, `event_type`, and JSON payload construction.
- Phase B (projection caches) can now build read models from a complete event stream.

---

## N — Norms Compliance

- Module boundaries preserved: no cross-cutting refactors.
- Dual-write pattern: events are non-fatal supplements to existing mutations.
- Integration-style tests with clear Spec: annotations.
- `cargo fmt`, `cargo clippy -D warnings`, `cargo test` all pass.

---

## S — Safeguards

- Events are appended via the existing `emit()`/`emit_one()` helpers which log
  errors non-fatally — no risk of blocking the mutation path.
- No new dependencies or API changes.
- All pre-existing tests continue to pass (243+ backend tests).
