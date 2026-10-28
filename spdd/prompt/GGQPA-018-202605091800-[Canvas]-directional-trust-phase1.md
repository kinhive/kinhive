# REASONS Canvas — Story 18 Phase 1: Directional Trust Domain Model

| Field      | Value                                                                                                 |
| ---------- | ----------------------------------------------------------------------------------------------------- |
| Canvas ID  | GGQPA-018-202605091800-[Canvas]-directional-trust-phase1                                              |
| Story      | `spdd/archive/User-story-18/requirements/[User-story-18]per-space-directional-trust-model.md` Phase 1 |
| Status     | Implemented                                                                                           |
| Norms      | `spdd/template/backend-norms.md`                                                                      |
| Safeguards | `spdd/template/global-safeguards.md`                                                                  |
| Analysis   | `spdd/analysis/GGQPA-XXX-202605091500-[Analysis]-bilateral-trust-and-sharing-primitives.md`           |

---

## R — Requirement

Phase 1 introduces the **directional trust domain model**: event-sourced trust grants that control per-space, per-peer discoverability and sync permissions.

Required scope:

1. `TrustCaps` value type: `{ can_discover, can_sync_from, can_announce_to }`.
2. `TrustGrant` aggregate: `(granter_node_id, grantee_node_id, space_id, capabilities)`.
3. `TrustEvent` enum: `SpaceTrustGranted`, `SpaceTrustUpdated`, `SpaceTrustRevoked`.
4. `TrustState`: per-(granter, grantee) pair, maps space_id → TrustCaps.
5. `TrustReducer` implementing the `DomainReducer` trait (pure function).
6. `Trust` variant in `DomainEvent` envelope with stream routing.
7. `trust_event` builder in `event_emitter.rs`.
8. `trust_state_cache` projection table + replay + routing in projection_cache.
9. Migration `0001_trust_state_cache.sql`.
10. Trust query API: `trust_caps_for_space(granter, grantee, space)` and `is_discoverable_by(granter, grantee, space)` on `ProjectionCache`.

Out of scope: migration from global `trusted: bool` (Phase 2), ALPN protocol (Phase 3), API endpoints (Phase 4).

---

## E — Existing Context

- `DomainEvent` envelope wraps `Ticket`, `Peer`, `Sync` variants — Trust follows the same pattern.
- `emit_strict()` appends events and refreshes projection caches.
- `refresh_projection_caches_for_events()` routes by stream_id prefix (`ticket:`, `peer:`, now `trust:`).
- `DomainReducer` trait: `(State, Event) → (State, Vec<Effect>)` — pure, deterministic.
- `PeerAccessState.trusted: bool` is the legacy global trust flag (not touched in Phase 1).

---

## A — Approach

### Stream Keying

Trust streams are keyed by `trust:{granter_node_id}:{grantee_node_id}`. Each stream contains all trust events for a specific directional pair, across all spaces. This means a single `TrustState` per pair holds the full per-space capability map.

### Reducer Semantics

- `SpaceTrustGranted` → inserts/overwrites the space entry in `grants` map
- `SpaceTrustUpdated` → same effect, different event_type for audit clarity
- `SpaceTrustRevoked` → removes the space entry from `grants` map

### Projection Pattern

Follows the peer_state_cache pattern exactly:

- `trust_state_cache` table: `(stream_id PK, state_json, last_sequence, updated_at)`
- `project_trust_stream()`: replay events → upsert cache → snapshot if >100 events
- `replay_trust_stream()`: load snapshot + fold subsequent events through `TrustReducer`
- Routing: `refresh_projection_caches_for_events()` handles `"trust:"` prefix

---

## S — Spec Pointers

- `specs/authorization.md` § "Directional Trust Model" — documents the trust grant semantics
- `specs/authorization.md` § "Defence-in-Depth Layers" — trust is a new layer
- Analysis: bilateral-trust-and-sharing-primitives.md — full design rationale

---

## O — Out of Scope

- Migrating existing `PeerAccessState.trusted` to per-space grants (Phase 2)
- ALPN trust negotiation protocol (Phase 3)
- REST API endpoints for trust management (Phase 4)
- Write capability delegation (`can_author`) — deferred to future story
- Trust delegation (transitive grants) — explicitly not wanted

---

## N — Non-Functional

- Trust reducer is pure (no I/O) — testable without database
- Projection cache follows the same SQLite pattern as peer/ticket caches
- No new external dependencies
- Zero clippy warnings, cargo fmt clean

---

## S — Summary of Changes

| File                                            | Change                                                                                                                                                      |
| ----------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `src/domain/trust_reducer.rs`                   | NEW: TrustCaps, TrustGrant, TrustState, TrustEvent, TrustEffect, TrustReducer + 7 unit tests                                                                |
| `src/domain/mod.rs`                             | Add `pub mod trust_reducer`                                                                                                                                 |
| `src/domain/events.rs`                          | Add `Trust` variant to `DomainEvent` + stream_id/event_type/payload_json arms                                                                               |
| `src/domain/event_emitter.rs`                   | Add `trust_event()` builder                                                                                                                                 |
| `src/store/projection_cache.rs`                 | Add TrustStateCacheRow, trust projection/replay/cache methods, routing for `"trust:"` prefix, `trust_caps_for_space()` and `is_discoverable_by()` query API |
| `src/sql/migrations/0001_trust_state_cache.sql` | NEW: trust_state_cache table + index                                                                                                                        |
| `specs/authorization.md`                        | Add § Directional Trust Model section                                                                                                                       |
