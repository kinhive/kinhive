# Event Sourcing Adoption Roadmap (Analysis)

## Status

- State: Superseded by deeper analysis
- Execution: Not started
- Priority: Medium
- See: `spdd/analysis/GGQPA-XXX-202605041200-[Analysis]-event-sourcing-state-machine-reducers.md`

## Decision Summary

Recommended initial direction is a hybrid model:

- Append-only event log as write-side audit source.
- Existing SQLite tables remain query-side projections.
- Adopt incrementally per mutation path, inside one DB transaction.

## Key Constraints

- Existing architecture is `rusqlite`-centric.
- Introducing `sqlx` only for event-sourcing frameworks creates operational complexity (dual pools/migrations).
- Cross-aggregate operations (for example share join) make strict one-aggregate command pipelines less natural.

## Recommended Sequence

1. Add event and snapshot tables.
2. Introduce lightweight event store in existing persistence layer.
3. Start dual-write on highest-value flows (ticket lifecycle, grants).
4. Add audit endpoints and compensating-event undo workflows.

## Why This Is Analysis (Not Active Story Yet)

- Broad architecture change touching multiple stores and API flows.
- Requires SPDD full cycle with approved prompt contract.

## Next Trigger to Promote to Story

- Product decision that audit/undo is a scheduled deliverable for a release.

## Archive

- archived: 2026-11-09
- superseded-by: spdd/analysis/GGQPA-XXX-202605041200-[Analysis]-event-sourcing-state-machine-reducers.md
