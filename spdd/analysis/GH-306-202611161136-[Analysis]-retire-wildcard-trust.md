# Analysis: Retire the wildcard trust grant

## Status

- State: Active
- Readiness: implemented in the same change; this file records why the wildcard is deleted rather
  than converted, and what carries its use cases.
- Source: GH-306.

## Business Input

`space_id: "*"` was documented as "applies to all spaces — present and future" with three use
cases, and `TrustState::effective_caps` unioned the wildcard grant into every per-Space lookup.
Nothing on the enforcement side read that union:

- provider selection reads the exact-Space grant (`sync/content_discovery.rs` calls
  `trust_caps_for_space`), so a wildcard `can_sync_from` never let anybody fetch;
- blob authorization is share-scoped through projected peer grants, not trust state;
- the announce path, the last consumer of a wildcard-derived capability, was removed by GH-305.

What remained live was a row with `"*"` in `GET /api/trust/discoverable` and in `GET
/api/trust/grants`, plus a documented capability that grants nothing. A capability the product
advertises and does not enforce is worse than a missing one: it invites an operator to over-trust,
and it is a standing invitation for a future feature to "just" honour it.

## Decisions taken

**D1 — Delete the resolution, do not convert the grants.** Existing `"*"` rows grant nothing
effective today, so turning each into N per-Space grants would hand out access nobody approved.
The reducer drops a grant event that names `"*"`, which retires the rows on the next projection
rebuild (startup rebuilds every trust stream) without widening anything.

**D2 — The refusal lives at the API ingress and in the reducer.** `POST /api/trust/grant`
answers `400` for `spaceId: "*"` (TRUST-005), and `TrustReducer::reduce` ignores
`SpaceTrustGranted`/`SpaceTrustUpdated` carrying it. The API gate stops new grants; the reducer
gate is what makes a row written by an older node benign on replay, because the event log is the
source of truth and a replay would otherwise resurrect it.

**D3 — `effective_caps` is an exact-Space lookup.** One map read, and a query for the wildcard key
itself resolves `TrustCaps::none()` rather than whatever a legacy snapshot still holds. With that,
no code path — including one handed a hand-built `TrustState` — can obtain a capability from the
retired key.

**D4 — A cached wildcard survives only until the projection is rebuilt, and the replay drops it
explicitly.** `replay_trust_stream` now prunes `"*"` after loading a snapshot: a snapshot is the
one artifact that can carry the old key forward, and pruning it there means a node with more than
`snapshot_threshold` events on a trust stream does not keep serving the row until the stream
happens to change.

**D5 — The use cases move to two mechanisms, both of which emit explicit per-Space edges.**
GH-307 ("bundle": one action emits N per-Space grants for the Spaces that exist now, plus a
per-peer "include in new Spaces" toggle that emits a grant at creation time) and GH-308 (the
grantee-side catalog of offered Spaces). Neither can widen access without a new signed event,
which is the property the wildcard lacked. The spec names both rather than leaving a hole where
the removed section was.

**D6 — "The UI reports how many were retired" is not in this change.** The issue records it under
Desired outcome but the verification contract excludes it explicitly: there is no AC for a
count, and no UI surface reads trust grants today beyond the per-Space controls.

## Shape

```
POST /api/trust/grant { granteeNodeId, spaceId, canDiscover, canSyncFrom }
        │
        ├─ spaceId == ""            → 400 "spaceId is required"
        ├─ spaceId == "*"           → 400 (TRUST-005)
        └─ otherwise                → TrustEvent::SpaceTrustGranted | SpaceTrustUpdated
                                                │
                                    TrustReducer::reduce
                                                │
                             space_id == "*"  ──┴── ignored, no effect, no grant
                                                │
                                    trust_state_cache  (TrustState.grants)

replay: snapshot → prune "*" → replay events (same ignore rule) → cache rows
read:   effective_caps(space) = grants[space] | TrustCaps::none()
```

## What this does not do

- No conversion of existing wildcard grants into per-Space grants (D1).
- No per-peer "include in new Spaces" toggle and no bundle endpoint — GH-307.
- No offered-Space catalog — GH-308.
- No UI count of retired rows (D6).
- No change to `DELETE /api/trust/grant`: a wildcard row has nothing left to revoke, and the
  delete path answers `revoked:false` for it like any other absent pair.
