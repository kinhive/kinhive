# REASONS Canvas - Shared Folder UI Flow Redesign Phase 2 and 3

| Field       | Value                                                                                                  |
| ----------- | ------------------------------------------------------------------------------------------------------ |
| Canvas ID   | GGQPA-003-202605081230-[Canvas]-shared-folder-ui-flow-redesign-phase-2-and-3                           |
| Story       | `spdd/archive/User-story-3/requirements/[User-story-3]shared-folder-ui-flow-redesign-phase-2-and-3.md` |
| Status      | Implemented                                                                                            |
| Norms       | `spdd/template/frontend-norms.md`                                                                      |
| Safeguards  | `spdd/template/global-safeguards.md`                                                                   |
| Predecessor | Phase 1 terminology cleanup already completed                                                          |

---

## R - Requirement

Redesign the shared-folder UI so non-technical users manage folder sharing from the folder context instead of a global ticket form.
Folder details must combine metadata, sync status, people with access, and link generation in one cohesive flow.

Required invariants:

1. Preserve current backend API names and response shapes.
2. Keep the existing Ripple/TSRX component patterns and light/dark CSS token system.
3. Make `Copy link` the primary post-generation action.
4. Surface incoming joined folders as a primary `Shared with me` navigation destination.
5. Express ticket constraints with friendly controls and badges using current `TicketConstraint` shapes.

---

## E - Existing Context

- `App.tsrx` currently renders a global `IssueTicketForm` above the folder list.
- `ShareDetails.tsrx` already loads folder metadata, sync progress, peers, and can issue simple read/write links.
- `SharePeerList.tsrx` shows peer access but currently uses raw peer ids without avatars and compact technical telemetry text.
- `TicketsTab.tsrx` currently mixes outgoing active links with incoming joined tickets.
- `CommandPalette.tsrx` and `WorkspaceTab` list primary workspace destinations.
- `tailwind.css` defines a refined teal cloud-drive palette, panel primitives, actions, fields, and empty states for light and dark themes.

---

## A - Approach

1. Move link generation into the folder details modal and remove the global Folders-tab create-link form.
2. Update `ShareCard` so folder cards expose a primary `Share` action and a secondary `Details` action.
3. Extend `ShareDetails` with access-level selection, reuse/expiry controls, constraint badges, generated link preview, and primary copy action.
4. Pass mount metadata into `ShareDetails` so edit links can be disabled for read-only local folders with friendly copy.
5. Add deterministic dependency-free peer avatars and friendlier status labels in people/access rows.
6. Split incoming joined tickets into a first-class `Shared with me` destination and keep `Links` focused on outgoing links.
7. Improve empty states with concise onboarding language and next-action cues while reusing existing tokens and panel styles.

---

## S - Safeguards

- No backend endpoint, API input, or response-shape changes.
- No new dependencies.
- No Story 4/6/10/11 scope expansion.
- No hardcoded visual language outside existing CSS variables and component primitives.
- Do not touch pre-existing local `opencode.jsonc` changes.
- Do not weaken tests to pass.

---

## O - Outcome

Users can start sharing from a folder card, manage people and link access inside folder details, copy generated links as the obvious next step, and find incoming shared folders from primary navigation.

---

## N - Notes

- The existing design direction is retained as an airy teal-glass control plane.
- `Edit` link availability follows local folder writability when mount data identifies a read-only mount.
- Joined-ticket display remains read-only in this story because backend API renames and deeper access-management changes are out of scope.

---

## S - Success Checks

1. `pnpm --filter @kinhive/web test:unit` passes.
2. `pnpm --filter @kinhive/web build` passes.
3. `pnpm --filter @kinhive/web lint` passes or reports only unrelated pre-existing failures.
4. LSP diagnostics are clean for changed TS/TSRX files.
5. Manual UI verification confirms folder share flow, copy-link emphasis, and shared-with-me navigation are reachable.
