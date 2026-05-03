# User Story 3: Shared Folder UI Flow Redesign (Phase 2 and 3)

## Status

- State: Proposed
- Readiness: Ready to start
- Priority: Medium

## Story

As a non-technical user,
I want sharing and access actions to look and behave like familiar cloud-drive products,
so that I can manage shared folders without understanding P2P internals.

## Context

Terminology cleanup is already implemented (legacy phase 1 complete).
This story tracks only remaining UX/layout and visual-polish work.

## Acceptance Criteria

- [ ] Sharing actions are discoverable from folder context.
- [ ] Access management is integrated into folder details.
- [ ] Link constraints are expressed as user-friendly controls and badges.
- [ ] Sync state and empty states are understandable for non-technical users.

## Delivery Phases

### Phase 2: Layout and Interaction Improvements

- [ ] Merge link generation into folder-level Share action.
- [ ] Show "People with access" inline in folder details.
- [ ] Make "Copy link" primary action.
- [ ] Add access-level selector (View/Edit).
- [ ] Represent constraints (expiry/max uses) with clear toggles and badges.
- [ ] Surface "Shared with me" section in primary navigation.

### Phase 3: Visual Polish

- [ ] Design sharing modal pattern.
- [ ] Add user avatars/identicons for connected members.
- [ ] Replace technical sync state labels with friendly status indicators.
- [ ] Add high-quality empty states and onboarding cues.

## Out of Scope

- Backend API renames (frontend terminology only).

## Related Artifacts

- `packages/web/src/`
- `docs/05-project-structure-and-guidelines.md`
