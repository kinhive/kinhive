# User Story 33: Granular Trust Scope Patterns

## Status

- State: Draft
- Readiness: Needs design - Cedar-based approach selected, policy templates to define
- Priority: Medium (future enhancement)
- Depends on: Story 18 (per-space directional trust) ✅, Wildcard trust concept ✅

## Story

As a user managing trust relationships,
I want to grant trust at granularities between "one specific space" and "all spaces" (wildcard),
so that I can express patterns like "all spaces in a group", "all spaces matching a tag", or "all spaces created after date X" without managing per-space grants individually.

## Problem

The current trust model supports two extremes:

1. **Per-space**: `space_id: "space_abc123"` - trust for exactly one space
2. **Wildcard**: `space_id: "*"` - trust for ALL spaces, present and future

Real-world trust relationships often fall between these extremes:

- "Trust this peer for all spaces in my 'Work' group"
- "Trust this peer for all spaces tagged 'public'"
- "Trust this peer for all spaces I create after today"
- "Trust this organizational node for all spaces except 'private-\*'"

Without intermediate granularity, users must either over-trust (wildcard) or manually manage individual grants (tedious, error-prone, doesn't cover future spaces automatically).

## Design Decision: Cedar Policy Engine

**Chosen approach**: Option C - Cedar-based policy trust. Cedar is already integrated for authorization and should be the single engine for all permissioning-related concepts.

### Architecture

Two tiers of policy authoring:

1. **Predefined policy templates** (most users) - a small set of common patterns selectable from UI, stored as Cedar policies under the hood
2. **Full Cedar policy editor** (advanced users) - direct Cedar policy authoring for complex or custom trust patterns

### Predefined Policy Templates

Templates the system ships with (Cedar generated from user selections):

| Template      | User sees                               | Cedar equivalent                                             |
| ------------- | --------------------------------------- | ------------------------------------------------------------ |
| Single space  | "Trust for [Space X]"                   | `permit(...) when { resource == Space::"id" }`               |
| All spaces    | "Trust for all spaces"                  | `permit(...)` (no resource constraint)                       |
| Space group   | "Trust for group [Work]"                | `permit(...) when { resource in SpaceGroup::"work" }`        |
| Tagged spaces | "Trust for spaces tagged [public]"      | `permit(...) when { resource.tags.contains("public") }`      |
| Temporal      | "Trust for spaces created after [date]" | `permit(...) when { resource.created_at > datetime("...") }` |

### Entity Model Extensions

Cedar entities needed beyond current model:

- `SpaceGroup` - container entity; spaces are `in` a group
- Space entity attributes: `tags: Set<String>`, `created_at: Long`
- Peer entity (already exists as principal)

### Resolution Flow

```
trust_check(peer, action, space) ->
  1. Build Cedar request with peer as principal, space as resource
  2. Evaluate all active policies for this peer
  3. Cedar returns permit/deny (union of matching policies)
```

This replaces the current `effective_caps()` HashMap lookup with Cedar evaluation. The existing per-space and wildcard grants become Cedar policies themselves (migration path).

## Rejected Alternatives

### Option A: Glob/prefix patterns

Space IDs are opaque hashes (NamespaceId), not human-readable paths. Glob patterns require a namespace/folder layer that doesn't exist. Would create a parallel resolution system alongside Cedar.

### Option B: Space groups without Cedar

Extra management surface with limited expressiveness. Groups are useful as a concept but should be Cedar entities, not a separate resolution system.

### Option D: Hierarchical scope sentinels

Complex resolution logic, creates yet another pattern-matching system. Cedar already handles hierarchical membership via `in` operator.

## Acceptance Criteria (Preliminary)

- [ ] At least 3 predefined policy templates implemented (single space, all spaces, space group)
- [ ] `SpaceGroup` Cedar entity type with add/remove space membership
- [ ] Trust evaluation delegates to Cedar engine for all grant checks
- [ ] Existing per-space and wildcard grants migrated to Cedar policies (backward compatible)
- [ ] Advanced mode: user can view/edit raw Cedar policy text
- [ ] Integration test: create group policy -> add space to group -> verify access granted
- [ ] Integration test: remove space from group -> verify access revoked

## Out of Scope (for this story)

- Full Cedar policy editor UI (separate frontend story)
- Automatic space classification/tagging
- Negative/exclusion patterns (v1 is additive only, use `forbid` in Cedar for advanced users)
- Cross-peer group synchronization (groups are local concepts)

## Technical Notes

- Current `TrustState.grants: HashMap<String, TrustCaps>` migrates to Cedar policy storage
- `effective_caps()` becomes a Cedar evaluation call
- Cedar policy engine already integrated in ticket_store - extend to trust evaluation
- Space metadata (tags, creation time) requires extending space entity in Cedar context
- Policy templates are Rust functions that generate Cedar policy text from user parameters
- Predefined templates should cover 90%+ of use cases; full Cedar is the escape hatch
