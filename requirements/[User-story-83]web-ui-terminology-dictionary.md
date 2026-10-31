# User Story 83: UI terminology dictionary and user-facing copy cleanup

## Status

State: Done
Readiness: Shipped in PR #68 (`feat(web): UI terminology dictionary and copy cleanup`, merged 2026-10-28, merge commit `699638e`); re-verified against `origin/master` on 2026-10-31: `packages/web/src/client/i18n/` holds `en.mts`, `pl.mts`, `index.mts` and `i18n.test.mts` with `pl.mts` active, `pnpm --filter @kinhive/web test:unit` passes 229 tests across 30 files (including the i18n key-parity, label-family, banned-wording and status-vocabulary tests plus the single-use invite meta test), `pnpm lint` and `pnpm format:check` are clean, no "Control Plane", "preview stage", "lifecycle events" or "Join Shared Folder" literal remains in `packages/web/src/client`, `packages/web/e2e/ui-smoke.spec.mts` carries the finding 7, 9 and 11 tests with no `test.fail` marker, and `.github/instructions/web.instructions.md` § UI Terminology carries the mapping table. The functional e2e suite was not re-run in this correction (it needs a compiled backend); its ship-time result was 14 passed with `ui-smoke` at 30 passed.

Progress: Implemented as the terminology dictionary `packages/web/src/client/i18n/` (`en.mts` as
`as const`, `pl.mts` typed against `keyof typeof en`, one accessor `t()`/`tf()` in `i18n/index.mts`);
`pl.mts` ships active (Polish product labels verbatim from the analysis table, English mapping
values in `en.mts` as the code/fallback). Every user-facing string of the client components reads
from the dictionary and nav labels change only in `navigation.mts` (`NavItem` gained a `pinned`
flag so `AppNav` no longer pins by group label). Share and Join flows are one label family each
(`action.shareFolder`/`share.*`, `action.addFromLink`/`join.*`), required fields carry
`aria-required` plus a visual asterisk (no "(required)" text), the Join modal preview note is gone,
the "Filesharing Control Plane" tagline is dropped, and the invite meta derives from the API
constraints (a single-use link shows no use count; status is one of Active / Used / Turned off,
`links.status.*`). `pl.mts` is typed against `keyof typeof en`, so a missing key fails the build
(TS2741). The label constants at the top of `packages/web/e2e/ui-smoke.spec.mts` follow the
dictionary, and the spec's finding 7, 9 and 11 tests pass without `test.fail`. The peer row's action
block carries `shrink-0`, which keeps the nowrap revoke button inside its block at a 390px viewport
when the People tab renders live peer rows.

## Story

As a Kinhive user, I want every action to keep the same name from the button I press to the
dialog it opens and the button that confirms it, and I want no developer notes or contradictory
labels on screen, so that I always know what will happen.

## Problem

From the UI/UX review (`spdd/analysis/ui-redesign/redesign-proposal.md`, published on branch
`docs/ui-redesign-proposal`):

- **Finding 9 (Med) — label drift.** "Share a Folder" opens a modal titled "New Shared Folder";
  "Join Shared Folder" opens "Add Shared Folder" whose submit says "Add Folder". Three names per
  action.
- **Finding 7 (Med) — developer copy in production.** The Join modal shows "Link Details (preview
  stage) — Backend link-introspection endpoint is planned…".
- **Finding 11 (Low) — contradictory link meta.** The Links tab shows "single-use · Uses: 5".
- Jargon throughout: "Filesharing Control Plane", "No lifecycle events yet.", all-caps EDIT/VIEW
  badges, "Relay / Known addresses / Active watchers" shown by default.
- Labels are string literals scattered across `packages/web/src/client/App.tsrx` and
  `packages/web/src/client/components/*`, so a consistent change today means many edits.

## Desired Outcome

- **Typed dictionaries** `packages/web/src/client/i18n/en.mts` and `packages/web/src/client/i18n/pl.mts`
  as `as const` objects, with the PL object typed against `keyof typeof en` so a missing key fails
  the build. `WorkspaceTab` ids and API names do not change.
- **Terminology mapping** (EN values below; PL values come from the analysis table):

  | Code key                                            | Current                                             | New (EN)                                   |
  | --------------------------------------------------- | --------------------------------------------------- | ------------------------------------------ |
  | `app.title`                                         | Kinhive / Filesharing Control Plane              | Kinhive                                 |
  | `nav.overview`                                      | Status                                              | Overview                                   |
  | `nav.folders`                                       | Folders                                             | My folders                                 |
  | `nav.shared`                                        | Shared with me                                      | Shared with me                             |
  | `nav.links`                                         | Links                                               | Invites                                    |
  | `nav.people`                                        | People                                              | People with access                         |
  | `nav.settings`                                      | Storage                                             | Settings                                   |
  | `action.shareFolder`, `share.title`, `share.submit` | Share a Folder / New Shared Folder / Create         | Share folder / Share folder / Share        |
  | `action.addFromLink`, `join.title`, `join.submit`   | Join Shared Folder / Add Shared Folder / Add Folder | Add from link / Add folder from link / Add |
  | `field.name`                                        | Folder Name                                         | Name                                       |
  | `field.localPath`                                   | Local Folder (required) / Destination directory     | Folder on this device                      |
  | `field.inviteLink`                                  | Invite Link                                         | Invite link                                |
  | `field.suggested`                                   | Quick Select Storage                                | Suggested locations                        |
  | `action.choose`                                     | Browse                                              | Choose…                                    |
  | `folder.invite`                                     | Share                                               | Invite                                     |
  | `access.edit` / `access.view`                       | EDIT / VIEW                                         | Can edit / View only                       |
  | `links.title`                                       | Active Links                                        | Active invites                             |
  | `links.disable`                                     | Disable                                             | Turn off link                              |
  | `people.revoke`                                     | Remove access                                       | Remove access                              |
  | `device.*`                                          | Device Status / Device ID                           | This device / Device ID                    |
  | `activity.empty`                                    | No lifecycle events yet.                            | No activity yet.                           |
  | `theme.toDark`                                      | Switch to dark mode                                 | Switch to dark mode                        |

- The mapping is applied consistently: the trigger button, the modal title and the submit button of
  each action read from the same dictionary family.
- Required fields are marked with `aria-required` plus a visual asterisk instead of "(required)" text.
- The Join modal developer preview note is removed.
- Invite usage meta is derived from the invite's actual policy so a single-use invite never shows a
  multi-use count; status is shown as one of Active / Used / Turned off.
- `.github/instructions/web.instructions.md` → "UI Terminology" is updated to this mapping.

## Migration Plan

1. Create `i18n/en.mts` and `i18n/pl.mts` with the keys above and a small typed accessor.
2. Replace literals in `App.tsrx`, `CreateShareForm.tsrx`, `JoinShareForm.tsrx`, `ShareCard.tsrx`,
   `ShareDetails.tsrx`, `TicketsTab.tsrx`, `PeersTab.tsrx`, `OverviewTab.tsrx`, `ActivityStream.tsrx`,
   `ThemeToggle.tsrx`, `MountQuickSelect.tsrx`, `CommandPalette.tsrx` (or `navigation.mts` if Story 82
   has landed).
3. Remove the Join modal preview note; fix the invite usage meta in `TicketsTab.tsrx`.
4. Update the label constants at the top of `packages/web/e2e/ui-smoke.spec.mts` (they exist so this
   is a one-place edit).
5. Update the "UI Terminology" table in `.github/instructions/web.instructions.md`.
6. Locale selection mechanics beyond a single default are a follow-up; this story establishes the
   dictionaries and one active locale.

## Verification

- e2e: `packages/web/e2e/ui-smoke.spec.mts`. The "known UX defects" tests for findings 7, 9 and 11
  are marked `test.fail` and must turn green with this story; remove their `test.fail` markers and
  update the label constants in the same PR.
- Type check: removing a key from the PL dictionary fails `pnpm build`.
- Frontend tests updated for new labels; a test asserts trigger, title and submit of Share and Join
  come from the same dictionary family.
- Grep check: no remaining occurrences of "Control Plane", "preview stage", "lifecycle events" or
  "Join Shared Folder" in `packages/web/src/client`.
- `pnpm test:frontend`, `pnpm lint`, `pnpm format:check`, `pnpm build`.

## Risks

- **Test churn**: unit and e2e tests that select by label text break; mitigated by the e2e label
  constants and preferring role-based selectors.
- **Partial migration** leaves mixed old/new labels; the grep check and acceptance criteria guard it.
- **Invite meta fix** may expose a backend data question (a single-use invite with 5 uses); if the
  data itself is inconsistent, the UI shows the policy-correct status and the backend issue is filed
  separately.

## Out of Scope

- Moving Storage under Settings and collapsing technical device details (Story 84; this story only
  renames).
- Runtime language switcher UI.
- Changing `WorkspaceTab` ids, API field names or backend error messages.

## Acceptance Criteria

1. [x] **Given** the Share action
       **When** the user reads the trigger button, opens the modal and looks at the submit button
       **Then** they read "Share folder", "Share folder" and "Share" respectively, all sourced from
       the dictionary (terminology mapping applied consistently across trigger, title and submit).

2. [x] **Given** the Join action
       **When** the user reads the trigger button, the modal title and the submit button
       **Then** they read "Add from link", "Add folder from link" and "Add" respectively, all sourced
       from the dictionary.

3. [x] **Given** the navigation and command palette
       **When** they render
       **Then** tab labels match the mapping table and are identical in both places.

4. [x] **Given** the Join modal
       **When** it opens
       **Then** no developer or preview copy is shown.

5. [x] **Given** a single-use invite in the Invites tab
       **When** it renders
       **Then** its meta never shows a use count above 1 and its status is one of Active, Used or
       Turned off.

6. [x] **Given** `i18n/en.mts` and `i18n/pl.mts`
       **When** a key exists in one but not the other
       **Then** the build fails.

7. [x] **Given** `packages/web/src/client`
       **When** searched after this story
       **Then** no user-facing string from the "Current" column that the mapping replaces remains as
       a literal in components.

8. [x] **Given** `.github/instructions/web.instructions.md`
       **When** this story is done
       **Then** its "UI Terminology" section reflects the mapping table.

9. [x] **Given** `packages/web/e2e/ui-smoke.spec.mts`
       **When** it runs after this story
       **Then** the finding 7, 9 and 11 defect tests pass without `test.fail`.
