# User Story 84: Web UI information hierarchy — Overview, Settings and folder suggestions

## Status

State: Defined
Readiness: Ready after Story 82 lands (needs the shared navigation source and Settings slot); best after Story 83 for labels; traced to findings 8 and 10 of `spdd/analysis/ui-redesign/redesign-proposal.md`.

Progress: Implemented as mandated. The Overview leads with a status line (online state, folder
count, pending count), then "My folders" (top 3 with a link to the full list), then "This device"
with its technical details (Device ID, relay, addresses, watchers) collapsed in a `<details>`
element. Activity is a right rail beside capped-width content (max 960px) at 1280px and above and
a card at the end of Overview below 1280px. `MountsTab` is folded into the Settings view as the
"Locations" section (`SettingsTab.tsrx`): directory locations only, with device paths
(`/dev/mapper/...` sources) behind per-row `<details>`. Folder suggestions in Share and Join list
directories only. Folder cards show name with access badge, then path, then actions; the full
share ID stays in the folder details view. Invites group by folder with a status pill. Recorded
API gap: `GET /api/mounts` returns only source/target/fsType/isReadOnly — it carries no directory
flag — so file bind mounts are filtered client-side by target shape (`mountUtils.isDirectoryMount`:
known system-file bind mounts, timezone-database paths, basenames with a file extension); exact
filtering needs a backend field and its own story, per the migration plan. Verified: `pnpm
test:frontend` (unit 218 incl. new Overview status-order/collapsed-details tests, suggestion-filter
tests, Locations filter/hidden-device-path tests, folder-card order tests and invite-grouping
tests; integration 28; functional e2e 14), `pnpm lint`, `pnpm format:check`, `pnpm build` all
green; the `ui-smoke` e2e suite runs green (36 passed, 8 project-skips at 1280px and 390px) with
the finding 8 and 10 defect tests added as passing tests without `test.fail` (the spec carried no
pre-existing defect tests for these findings, so there were no markers to remove) and the 44px
tap-target check extended over the Locations tab and the Share dialog. The run exposed a
pre-existing modal gap: Tab containment relied on the browser's dialog focus cycle, which passes
through the document root once per lap, so `Modal` now wraps Tab focus within the open dialog.

## Story

As a Kinhive user, I want the first screen to tell me whether things are working and show my
folders, with technical details and rarely used storage settings out of the way, and I want folder
pickers to suggest only folders, so that I can do the common jobs without wading through
infrastructure detail.

## Problem

From the UI/UX review (`spdd/analysis/ui-redesign/redesign-proposal.md`, published on branch
`docs/ui-redesign-proposal`):

- **Finding 8 (Med) — wrong suggestions and leaked internals.** The Share and Join modals'
  quick-select offers files (`hostname`, `hosts`, `resolv.conf`) as folder destinations; the Storage
  tab lists container bind mounts under `/etc/*` alongside `/dev/mapper/...` device paths.
- **Finding 10 (Low) — flat hierarchy on desktop.** At 1280px the Activity column (320px) and the nav
  panel (728px tall) are mostly empty; three equal-weight columns flatten priority.
- Overview leads with device internals (Device ID, relay, known addresses, active watchers) instead
  of a status summary and the user's folders.
- Storage is a top-level tab although it is a rare, admin-like task.
- Folder cards surface the 64-character share ID inline, competing with name and actions.

## Desired Outcome

- **Overview** (`components/OverviewTab.tsrx`): a status line first (online state, folder count,
  pending count), then "My folders" (top 3 with a link to the full list), then "This device" with
  technical details (Device ID, relay, addresses, watchers) collapsed in a `<details>` element.
- **Activity**: below 1280px it is a card at the end of Overview only; at 1280px and above it is a
  right rail beside capped-width content (~960px).
- **Settings**: Storage moves under Settings as "Locations" (`components/MountsTab.tsrx` content),
  shows directories only, and hides device paths such as `/dev/mapper/...` behind details.
  The Storage nav entry is replaced by Settings, pinned to the bottom of the nav (Story 82 slot).
- **Folder suggestions** (`components/MountQuickSelect.tsrx`): only directories are offered as
  destinations in Share and Join; regular files and system bind-mount files are excluded.
- **Folder card** (`components/ShareCard.tsrx`): name plus access badge, then path, then actions;
  the share ID is behind Details (or truncated with copy, per Story 80).
- **Invites**: grouped by folder with a status pill.

## Migration Plan

1. Depends on Story 82 (navigation source, Settings placement) and builds on Story 80 tokens; uses
   Story 83 dictionary keys when available.
2. Filter suggestions to directories in `MountQuickSelect.tsrx`, using information already returned
   by the existing mounts API; if the API cannot distinguish files from directories, record the gap
   and filter on the client by the available type field rather than changing the backend contract
   in this story.
3. Restructure `OverviewTab.tsrx` (status line, My folders, collapsed technical details).
4. Move Activity placement in `packages/web/src/client/App.tsrx` (Overview card below 1280px, right
   rail at 1280px and above); cap content width.
5. Fold `MountsTab.tsrx` into a Settings view with the Locations section; update `navigation.mts`.
6. Reorder `ShareCard.tsrx`; group the Invites list in `TicketsTab.tsrx` by folder.

## Verification

- e2e: `packages/web/e2e/ui-smoke.spec.mts`. The "known UX defects" tests for findings 8 and 10
  (file suggestions, device paths shown, desktop column weight) are marked `test.fail` and must
  turn green with this story; remove their `test.fail` markers in the same PR.
- Frontend unit tests: suggestion filter excludes non-directory entries; Overview renders the status
  line before the folder list; technical details are collapsed by default.
- Manual check at 390px and 1280px.
- `pnpm test:frontend`, `pnpm lint`, `pnpm format:check`, `pnpm build`.

## Risks

- **API shape**: if mount entries do not carry a reliable directory flag, filtering may need a
  backend change, which would be split into its own story (backend contracts are out of scope here).
- **Discoverability**: moving Storage under Settings may surprise existing users; mitigated by the
  command palette still reaching it.
- **Deep links / habits** to the old Storage tab id; `WorkspaceTab` ids remain stable or are aliased.

## Out of Scope

- Backend changes to the mounts or shares APIs.
- URL hash routing.
- The FAB/action sheet primary-action entry point.
- New Settings content beyond Locations and the theme toggle.

## Acceptance Criteria

1. [x] **Given** the Share or Join modal
       **When** suggested locations are listed
       **Then** only directories appear; entries such as `hostname`, `hosts` and `resolv.conf` do not.

2. [x] **Given** the Settings view
       **When** Locations are shown
       **Then** only directories are listed and device paths such as `/dev/mapper/...` are hidden
       until the user expands details.

3. [x] **Given** the navigation
       **When** it renders
       **Then** there is no top-level Storage entry and Settings is reachable from the nav and the
       command palette.

4. [x] **Given** the Overview tab
       **When** it renders
       **Then** a status line is first, followed by up to 3 of the user's folders, followed by This
       device with technical details collapsed by default.

5. [x] **Given** a viewport of 1280px or wider
       **When** the app renders
       **Then** Activity appears as a right rail beside capped-width content; below 1280px it appears
       only as a card at the end of Overview.

6. [x] **Given** a folder card
       **When** it renders
       **Then** the order is name with access badge, path, actions, and the full share ID is not shown
       inline.

7. [x] **Given** a 390px viewport on every view touched by this story
       **When** it renders
       **Then** there is no horizontal overflow and all controls keep a 44px tap target.

8. [x] **Given** `packages/web/e2e/ui-smoke.spec.mts`
       **When** it runs after this story
       **Then** the finding 8 and 10 defect tests pass without `test.fail`.
