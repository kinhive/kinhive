# User Story 30: Cross-Version Enum Compatibility

## Status

- State: Done
- Readiness: Fully implemented in commit 1c4b4ee
- Priority: High (data integrity — prevents crash on downgrade or future protocol evolution)
- Depends on: None
- Related: `spdd/archive/User-story-30/analysis/GGQPA-XXX-202605101200-[Analysis]-cross-version-enum-compatibility.md`

## Story

As a peer running an older version of the application, I want unknown enum variants from a newer version to be handled gracefully, so that my application starts and functions for known operations instead of crashing.

## Problem

All event/state enums use serde_json externally-tagged serialization with no catch-all variant. When a newer version writes an event with a new variant to SQLite, an older version attempting to deserialize it crashes on `serde_json::from_str`. Additionally, `PathKind::from_str` and `ConflictKind::from_str` call `bail!` on unknown values instead of degrading gracefully.

See analysis document for full serialization inventory and cross-version breakage scenarios.

## Implementation Plan

### Tier 1: Serde-Level Tolerance (Critical)

Add `#[serde(other)]` catch-all `Unknown` variant to event and state enums:

1. `TicketEvent` — 10 variants + `Unknown`
2. `PeerEvent` — 7 variants + `Unknown`
3. `SyncEvent` — 6 variants + `Unknown`
4. `TrustEvent` — 3 variants + `Unknown`
5. `TicketState` — 4 variants + `Unknown`
6. `SyncState` (domain) — 5 variants + `Unknown`

Reducer changes:

- Each reducer's `apply` method gets a wildcard arm: `Unknown => { tracing::warn!(...); (state, vec![]) }`
- Projection cache decoders skip `Unknown` events with a log warning

Test coverage:

- Round-trip test: serialize `Unknown` → JSON → deserialize → verify variant
- Replay test: inject an event with a fabricated unknown variant name → verify projection rebuild succeeds

### Tier 2: Manual Deserialization Fallbacks

- `PathKind::from_str`: replace `bail!("unknown path kind")` with `Ok(PathKind::Unknown)`
- `ConflictKind::from_str`: replace `bail!("unknown conflict kind")` with `Ok(ConflictKind::Unknown)`

### Tier 3: API Surface `#[non_exhaustive]`

Add `#[non_exhaustive]` to API-facing enums for future crate extraction:

- `ConnectionPath`, `SyncState` (handler), `ShareCapability`, `TransferDirection`
- `ReconciliationAction`
- Add wildcard arms to all `match` statements on these enums

## Acceptance Criteria

- [ ] All 6 event/state enums have `#[serde(other)]` `Unknown` variant
- [ ] Reducers skip `Unknown` events without crashing, with tracing::warn
- [ ] `PathKind` and `ConflictKind` degrade to `Unknown` on unrecognized values
- [ ] API enums have `#[non_exhaustive]`
- [ ] Test: unknown JSON variant deserializes to `Unknown` instead of error
- [ ] Test: projection rebuild succeeds when event store contains unknown variants
- [ ] All existing tests pass (no regressions)
- [ ] `cargo clippy -- -D warnings` passes

## Scope Out

- Versioned event schemas or schema migration framework
- Protocol-level enum hardening (no enums on wire today)
- Protobuf/FlatBuffers migration
- Frontend handling of unknown API enum values (already graceful)

## Archive

- archived: 2026-10-28
