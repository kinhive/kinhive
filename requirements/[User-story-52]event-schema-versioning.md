# User Story 52: Event Schema Versioning

## Status

- State: Draft
- Readiness: Analysis complete (GGQPA-007), needs design discussion
- Priority: Medium (forward compatibility — proactive before breaking changes)
- Origin: Architecture analysis GGQPA-007 § "No event schema versioning"

## Story

As a backend developer,
I want domain events to carry a schema version,
so that future event format changes can be handled gracefully without breaking existing stored events.

## Problem

Events are serialized as JSON without version metadata. If the shape of an event changes (e.g., adding a required field to `SpaceTrustGranted`), existing stored events will fail to deserialize.

Current mitigation: `#[serde(other)]` on event enums provides forward compatibility for _new_ event variants, but not for _changed_ fields within existing variants.

## Design

### Envelope Pattern

Wrap events in a versioned envelope at the storage layer:

```rust
#[derive(Serialize, Deserialize)]
struct EventEnvelope {
    version: u32,       // Schema version (starts at 1)
    event_type: String, // Discriminator for migration routing
    payload: Value,     // Raw JSON payload
}
```

### Migration Strategy

When deserializing an event with `version < CURRENT_VERSION`:

1. Look up migration function: `migrate_v1_to_v2(payload) → payload`
2. Apply migrations sequentially until at current version
3. Deserialize final payload into current event type

### Implementation Path

1. Add `schema_version` column to events table (default 1 for existing)
2. Current events are version 1 — no migration needed yet
3. When first breaking change occurs, add migration function v1→v2
4. Test roundtrip: serialize v1, migrate to v2, verify state

### What This Does NOT Do

- Does NOT require migrating existing events in-place (lazy migration on read)
- Does NOT change the event emission path (version auto-stamped)
- Does NOT add complexity until the first actual schema change

## Acceptance Criteria

- [ ] `schema_version` column added to events table (default: 1)
- [ ] Event serialization stamps current version
- [ ] Event deserialization checks version and routes through migration chain
- [ ] Migration chain is extensible (add v1→v2 when needed)
- [ ] All existing events deserialize as version 1 without migration
- [ ] Integration test: manually insert a "future" v0 event, verify migration applies
- [ ] No breaking changes to existing event format

## Risk Assessment

| Risk                                    | Severity | Mitigation                                                               |
| --------------------------------------- | -------- | ------------------------------------------------------------------------ |
| Over-engineering before actual need     | Medium   | Minimal implementation — just add version column + deserialization check |
| Migration chain becomes complex         | Low      | Lazy migration means old events stay as-is; only migrated on read        |
| Performance overhead of migration check | None     | Single integer comparison; hot path skips if version matches             |

## Scope Out

- Automatic in-place migration of all stored events (too expensive, not needed)
- Event type registry / schema catalog (overkill for current scale)
- Cross-service event compatibility (single service for now)

## Dependencies

- Story 49 (transaction wrapping) — complementary; version column added in same migration
