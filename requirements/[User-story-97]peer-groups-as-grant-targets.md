# User Story 97: Peer groups as grant and invite targets (ring-style)

## Status

State: Draft
Readiness: Outline only — three design decisions are open (group scope, interaction with Story 88, permission vocabulary); needs owner prioritization before analysis.
Origin: Proposed 2026-10-29 from a cross-project comparison (Chorrent, ringdrop) against Kinhive; Draft — awaiting owner prioritization.

## Story

As a Space owner who shares with the same set of people again and again,
I want to put peers into a named group and grant or invite the whole group at once,
so that sharing with "the team" is one action, and removing someone from the team removes their group-derived access everywhere.

## Problem

- Trust grants, entitlements, and invites are per peer today (Story 18 directional trust,
  Story 32 Space invites). Sharing one Space with N peers takes N grants; revoking takes N
  revocations; there is no "share with the team" primitive.
- Story 33 (Draft) adds granular trust scopes over **Spaces** (tags, groups of Spaces,
  wildcard). It does not group **peers**. The two are complementary: Story 33 answers "which
  Spaces", this card answers "which peers".
- Without peer groups, offboarding a team member means finding and revoking every individual
  grant, which is error-prone.

Origin idea: ringdrop's rings — named groups of peers with typed permissions
(Read/Write/Delete) that are checked at the connection gate before any data is sent. Granting
and revoking happens per ring, and removing a member takes effect immediately.

## Approach (outline)

1. **Named local groups of node IDs**, event-sourced like the rest of the backend state
   (domain events via `emit_strict`, pure reducer, projection cache).
2. **Groups as targets.** A group can be the target of a directional trust grant and the
   audience of an invite.
3. **Cedar sees membership.** Group membership is passed to Cedar as context, so policy
   decisions stay deny-by-default and testable in one place.
4. **Membership changes are events.** Add/remove member events are projected; removing a
   member revokes the access that member held only through the group (individual grants stay).
5. **Spec.** New normative statements in `specs/authorization.md` with bound tests.

```mermaid
sequenceDiagram
    participant Owner
    participant Backend as Owner backend
    participant Cedar
    participant Member as Group member
    Owner->>Backend: create group and add member
    Backend->>Backend: emit GroupCreated and MemberAdded
    Owner->>Backend: grant Space to group
    Backend->>Backend: emit group grant event
    Member->>Backend: request Space content
    Backend->>Cedar: evaluate with group membership context
    Cedar-->>Backend: allow
    Backend-->>Member: serve content
    Owner->>Backend: remove member from group
    Backend->>Backend: emit MemberRemoved and revoke group-derived access
    Member->>Backend: request Space content
    Backend->>Cedar: evaluate with updated membership
    Cedar-->>Backend: deny
    Backend-->>Member: refuse before any payload
```

## Acceptance Criteria

- [ ] Given no groups, When the owner creates a named group with two peers, Then the group and its members are visible through the API and survive a restart (event replay).
- [ ] Given a group, When the owner grants a Space to the group, Then each member gets access without an individual grant.
- [ ] Given a member with access only through the group, When the owner removes the member, Then that member's access stops within a defined, tested bound.
- [ ] Given a member who also holds an individual grant, When the member is removed from the group, Then the individual grant is unaffected.
- [ ] Given a peer added to a group after the grant, When it requests content, Then the defined semantics for late joiners apply (decided in Open Question 1/2) and are tested.
- [ ] Every membership change is an auditable domain event.
- [ ] Cedar decision tests cover member allowed, non-member denied, and removed-member denied.

## Dependencies

- Story 18 (per-space directional trust — Done, archived) — grant model this card extends.
- Story 32 (Space invite as user-facing primitive — archived) — invite audience.
- Story 33 (granular trust scope patterns — Draft) — related; groups of Spaces, not peers.
- Story 88 (per-entitlement revocation cascade — Defined) — interaction (Open Question 2).
- Cedar policy tests under `packages/backend/src/domain/`.

## Risks

| Risk                                                    | Mitigation                                                                |
| ------------------------------------------------------- | ------------------------------------------------------------------------- |
| Two revocation paths (individual and group) drift apart | One cascade path shared by both; tests for each combination.              |
| Group membership becomes a privilege-escalation vector  | Only the local owner edits groups; membership changes are audited events. |
| Scope creep into synced, multi-admin groups             | First cut is decided explicitly in Open Question 1.                       |

## Open Questions

1. **Local-only vs shared groups.** Are groups a private address book on one node, or shared
   and synced across peers (which raises who may edit them and how conflicts resolve)?
2. **Interaction with Story 88.** Story 88 records that per-entitlement revocation today does
   not tear down an established grant, and leaves the fix direction open (cascade like ticket
   revoke, or document it as future-claims-only). Group removal must not pick a different
   answer by accident: does removing a member cascade (grant, whitelist, read sync stop), or only
   gate future claims?
3. **Permission vocabulary.** Do groups need typed permissions (Read/Write/Delete like
   ringdrop), or do they map onto the existing read-only join plus directional write trust?
   A separate Delete permission would overlap with Story 91 (peer opt-out of destructive ops).
4. **Invites to a group.** Is an invite to a group one entitlement per member, or one shared
   entitlement with a group-bound audience?

## References

- `spdd/archive/User-story-18/requirements/[User-story-18]per-space-directional-trust-model.md`
- `spdd/archive/User-story-32/requirements/[User-story-32]space-invite-as-user-facing-primitive.md`
- `requirements/[User-story-33]granular-trust-scope-patterns.md`
- `requirements/[User-story-88]per-entitlement-revocation-cascade.md`
- `requirements/[User-story-91]peer-opt-out-of-destructive-operations.md`
- `specs/authorization.md`, `specs/ticket-lifecycle.md`
- ringdrop — rings with typed permissions checked at the connection gate (origin idea)
