# User Story 3: Shared Folder UI Flow Redesign (Phase 2 and 3)

## Status

- State: Done
- Readiness: Implemented
- Priority: Medium

## Story

As a non-technical user,
I want sharing and access actions to look and behave like familiar cloud-drive products,
so that I can manage shared folders without understanding P2P internals.

## Context

Terminology cleanup is already implemented (legacy phase 1 complete).
This story tracks only remaining UX/layout and visual-polish work.

## Acceptance Criteria

- [x] Sharing actions are discoverable from folder context.
- [x] Access management is integrated into folder details.
- [x] Link constraints are expressed as user-friendly controls and badges.
- [x] Sync state and empty states are understandable for non-technical users.

## Delivery Phases

### Phase 2: Layout and Interaction Improvements

- [x] Merge link generation into folder-level Share action.
- [x] Show "People with access" inline in folder details.
- [x] Make "Copy link" primary action.
- [x] Add access-level selector (View/Edit).
- [x] Represent constraints (expiry/max uses) with clear toggles and badges.
- [x] Surface "Shared with me" section in primary navigation.

### Phase 3: Visual Polish

- [x] Design sharing modal pattern.
- [x] Add user avatars/identicons for connected members.
- [x] Replace technical sync state labels with friendly status indicators.
- [x] Add high-quality empty states and onboarding cues.

## Out of Scope

- Backend API renames (frontend terminology only).

## Related Artifacts

- `packages/web/src/`
- `docs/05-project-structure-and-guidelines.md`
- `spdd/archive/User-story-3/prompt/GGQPA-003-202605081230-[Canvas]-shared-folder-ui-flow-redesign-phase-2-and-3.md`

## Archive

- archived: 2026-10-28
