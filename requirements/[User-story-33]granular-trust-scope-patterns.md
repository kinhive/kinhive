# User Story 33: Granular Trust Scope Patterns

## Status

- State: Draft
- Readiness: Needs design — extends wildcard trust to intermediate granularity
- Priority: Medium (future enhancement)
- Depends on: Story 18 (per-space directional trust) ✅, Wildcard trust concept ✅

## Story

As a user managing trust relationships,
I want to grant trust at granularities between "one specific space" and "all spaces" (wildcard),
so that I can express patterns like "all spaces in a folder", "all spaces matching a tag", or "all spaces created after date X" without managing per-space grants individually.

## Problem

The current trust model supports two extremes:

1. **Per-space**: `space_id: "space_abc123"` — trust for exactly one space
2. **Wildcard**: `space_id: "*"` — trust for ALL spaces, present and future

Real-world trust relationships often fall between these extremes:

- "Trust this peer for all spaces in my 'Work' folder"
- "Trust this peer for all spaces tagged 'public'"
- "Trust this peer for all spaces I create after today"
- "Trust this peer for spaces matching a naming pattern"
- "Trust this organizational node for all spaces except 'private-\*'"

Without intermediate granularity, users must either over-trust (wildcard) or manually manage individual grants (tedious, error-prone, doesn't cover future spaces automatically).

## Proposed Design Directions

### Option A: Glob/prefix patterns

Allow `space_id` in TrustGrant to be a pattern:

- `"work/*"` — matches all spaces with IDs starting with "work/"
- `"!private-*"` — exclusion pattern
- `"tag:public"` — metadata-based matching (requires space metadata)

**Pros**: Familiar, simple resolution. **Cons**: Space IDs are opaque hashes (NamespaceId), not human-readable paths. Would need a namespace/folder layer.

### Option B: Space groups/labels

Introduce a grouping layer:

- `SpaceGroup { group_id, label, space_ids: Vec<String> }`
- Trust grants can target a group_id instead of a space_id
- Adding a space to a group automatically inherits the group's trust grants

**Pros**: Works with opaque IDs, explicit membership. **Cons**: Extra management surface, group lifecycle.

### Option C: Policy-based trust (Cedar integration)

Express trust scope as a Cedar policy:

```cedar
permit(
    principal == Peer::"node_abc",
    action == Action::"sync_from",
    resource in SpaceGroup::"work"
);
```

**Pros**: Full expressiveness, already have Cedar engine. **Cons**: Complex UX, policy management overhead.

### Option D: Hierarchical scope with sentinel values

Extend the current `space_id` field to support a hierarchy:

- `"*"` — all spaces (existing wildcard)
- `"group:work"` — all spaces in the "work" group
- `"created_after:2026-06-01"` — temporal scoping
- `"space_abc123"` — specific space (existing per-space)

Resolution at query time: check specific → group → temporal → wildcard, union all matching.

**Pros**: Backward compatible, progressive enhancement. **Cons**: Complex resolution logic, needs space metadata.

## Acceptance Criteria (Preliminary)

- [ ] Design document choosing between options A–D (or hybrid)
- [ ] Define scope pattern syntax and resolution semantics
- [ ] `effective_caps()` resolves intermediate scopes correctly
- [ ] Existing per-space and wildcard grants continue to work unchanged
- [ ] At least one intermediate granularity implemented (e.g., space groups)
- [ ] Integration test: grant group trust → add space to group → verify access

## Out of Scope (for this story)

- UI for managing scope patterns (separate frontend story)
- Automatic space classification/tagging
- Negative/exclusion patterns (v1 is additive only)
- Cross-peer group synchronization (groups are local concepts)

## Technical Notes

- Current `TrustState.grants: HashMap<String, TrustCaps>` already uses String keys — extending key semantics is backward-compatible
- `effective_caps()` already does union resolution (specific + wildcard) — adding intermediate layers follows the same pattern
- Space metadata (labels, creation time) would require extending `MirrorStateStore` or a new metadata store
- Cedar policy engine is already integrated — Option C could reuse existing infrastructure
