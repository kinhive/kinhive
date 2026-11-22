# Analysis: Cross-Version Enum Compatibility for Peer Communication

## Status

- **ID**: GGQPA-XXX-202605101200-[Analysis]-cross-version-enum-compatibility
- **Date**: 2026-05-10
- **Scope**: packages/backend/src/domain/, packages/backend/src/store/, packages/backend/src/handlers/
- **Related Stories**: Story 3 (non-exhaustive enums, to be created)

## Context

This project is designed for peer-to-peer sync where different peers may run different versions of the application. A user on version X must be able to communicate with a user on version X+1 that introduces new enum variants for events, states, or capabilities. Today, an unknown enum variant causes a hard crash during deserialization.

## Serialization Format Inventory

All enum serialization in the backend uses **JSON via serde_json** — no bincode or postcard.

### Where Enums Are Serialized

| Surface                                        | Format                           | Direction                            | Unknown Variant Result                           |
| ---------------------------------------------- | -------------------------------- | ------------------------------------ | ------------------------------------------------ |
| Event store (`events` table, `payload` column) | serde_json externally-tagged     | Write on emit, Read on replay        | **Hard crash** (`serde_json::from_str` fails)    |
| State caches (`*_state_cache`, `state_json`)   | serde_json                       | Write on projection, Read on startup | **Hard crash**                                   |
| Snapshots (`snapshots`, `data`)                | serde_json                       | Write periodically, Read on startup  | Returns `None`, falls back to replay → **crash** |
| Mirror state (`PathKind`, `ConflictKind`)      | Manual `as_str()` / `from_str()` | SQLite strings                       | **`bail!` on unknown**                           |
| HTTP API responses                             | serde_json                       | Server → frontend only               | **Graceful** (frontend ignores unknowns)         |
| ALPN entitlement protocol                      | JSON structs (no enums on wire)  | Peer ↔ Peer                          | **Safe** (no enums)                              |

### Key Insight: Event Store Replay Is the Critical Path

The event store records `event_type` as a hand-mapped `&'static str` (e.g., `"TicketIssued"`) and `payload` as the serde_json serialization of the inner event struct. On replay, `serde_json::from_str::<TicketEvent>(&payload)` is called. If payload contains a variant that doesn't exist in the current binary's `TicketEvent` enum, deserialization fails and the entire projection rebuild crashes.

**Scenario**: Peer A (v2) issues a `TicketEvent::TransferredOwnership` event (new in v2). Peer A's event store now contains this event. If Peer A downgrades to v1, the projection cache rebuild will crash on the unknown event. More critically: if two peers share an iroh-docs namespace and events are replicated, Peer B (v1) receiving v2 events would crash.

However: **events are NOT currently replicated between peers**. Each peer has its own local SQLite event store. The only cross-peer data is the iroh-docs document content (file manifests). So the current risk is **local forward-compatibility only** (downgrade scenario), not cross-peer deserialization.

### Cross-Peer Enum Surfaces

The only cross-peer serialized data:

1. **iroh-docs document entries**: Key-value pairs with `author_id` as key prefix and file manifest data as value. These use custom binary formats, not Rust enums.
2. **ALPN entitlement claim protocol**: `EntitlementClaimRequest` / `EntitlementClaimResponse` — flat structs with `ok: bool`, `error: Option<String>`, `capability: Option<String>`. No enum variants.

**Conclusion**: There are currently **zero enum variants exchanged between peers**. The cross-version risk is entirely local (SQLite event store on downgrade) and future-facing (if we add enum-carrying protocol messages).

## Mitigation Strategy

### Tier 1: Serde-Level Tolerance (Critical)

Add a catch-all variant with `#[serde(other)]` to event and state enums:

```rust
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub enum TicketEvent {
    Issued { ... },
    Claimed { ... },
    // ... existing variants ...
    #[serde(other)]
    Unknown,
}
```

**Effect**: Unknown JSON variants deserialize to `Unknown` instead of crashing. Reducers skip `Unknown` events with a log warning. Projection caches continue working even if the event store contains future variants.

**Targets** (priority order):

1. `TicketEvent` (10 variants, most active)
2. `PeerEvent` (7 variants)
3. `SyncEvent` (6 variants)
4. `TrustEvent` (3 variants)
5. `TicketState` (4 variants, stored in cache)
6. `SyncState` domain (5 variants, stored in cache)

### Tier 2: Manual Deserialization Fallbacks (Medium)

For enums using manual `as_str()` / `from_str()`:

- `PathKind`: Change `anyhow::bail!` to return a fallback `PathKind::Unknown` variant
- `ConflictKind`: Same treatment

### Tier 3: `#[non_exhaustive]` for Match Exhaustiveness (Low)

Add `#[non_exhaustive]` to API-surface enums to force wildcard arms in downstream code:

- `ConnectionPath`, `SyncState` (handler), `ShareCapability`, `TransferDirection`
- `ReconciliationAction`

This is defensive for future crate extraction but has no runtime effect today.

### Tier 4: Future Protocol Hardening (Deferred)

When adding enum-carrying protocol messages (e.g., if the ALPN protocol evolves to include typed commands), use:

- Postcard or similar with length-prefixed variants and version tags
- Or JSON with `#[serde(other)]` catch-all variants
- Protocol version negotiation in the ALPN handshake

## Rejected Approaches

### Integer-Tagged Variants

Using `#[serde(tag = "type")]` with numeric discriminants. Rejected: adds complexity, serde's default externally-tagged JSON is already human-readable and debuggable. `#[serde(other)]` achieves the same tolerance more simply.

### Versioned Event Schema

Storing a `schema_version` alongside events and dispatching to versioned deserializers. Rejected: over-engineering for the current scale. The `Unknown` variant approach is simpler and sufficient.

### Protobuf / FlatBuffers

Binary serialization with built-in forward/backward compatibility. Rejected: massive migration effort, loses JSON debuggability. Consider only if the project moves to a high-throughput production scenario.

## Reducer Impact

When a reducer encounters `Unknown`:

```rust
match event {
    TicketEvent::Unknown => {
        tracing::warn!("Skipping unknown event variant during replay");
        // Return state unchanged, no effects
        (state, vec![])
    }
    // ... existing arms ...
}
```

This means an old binary **silently ignores** new events. The state projection will be incomplete (missing the effect of unknown events), but the application will start and function for known operations. This is the correct degradation behavior — the user sees "some features are not available" rather than a crash.

## Implementation Estimate

- **Tier 1**: ~2-3 hours. Add `Unknown` + `#[serde(other)]` to 6 event/state enums, add wildcard arms to all reducers, add test cases for unknown variant tolerance.
- **Tier 2**: ~30 min. Fix `PathKind` and `ConflictKind` fallbacks.
- **Tier 3**: ~1 hour. Add `#[non_exhaustive]` to API enums, add wildcard arms to match statements.
- **Tier 4**: Deferred, design-only.

## Recommendation

Implement Tiers 1-3 in a single PR. The critical fix is Tier 1 — without it, any future enum extension risks crashing peers on downgrade. Tier 4 is deferred until the protocol layer evolves beyond the current flat-struct ALPN messages.

Create a dedicated user story for implementation.
