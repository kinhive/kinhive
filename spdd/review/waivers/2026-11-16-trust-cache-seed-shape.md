## Trust cache seed serializes the current `TrustState`

### Scope

`packages/backend/tests/common/sqlite_seed.rs` — `batch_insert_trust_state_cache` now builds the `trust_state_cache.state_json` value from the domain types and serializes it, instead of writing a hand-made `serde_json::json!` literal. No production code, API or spec changes.

### Why lightweight

The fixture, not the behaviour, was stale. #307 put a bundle id beside the capabilities on every cached trust edge (`HashMap<String, TrustCaps>` became `HashMap<String, TrustGrant>`), so the flat `{"can_discover": …}` literal stopped decoding and `list_discoverable` answered `failed to decode trust cache for trust:granter-000:…`. That made the `memory-budget` step red on `main` at `bbe070b`, in `memory_budget_trust_discoverable_many_grants`.

### Risk check

Stronger than before, not weaker: the seeded value is now type-checked against the cached shape, so the next change to `TrustState` breaks this fixture at compile time instead of as a decode error inside a query. What the row contains is unchanged — 50 rows × 200 grants, both capabilities true, no bundle id.

### Follow-up

None. `TrustState` is built with `..TrustState::empty()`, so a new field it grows is picked up as its default; a new field on `TrustGrant` without a serde default fails to compile here, which is the point.
