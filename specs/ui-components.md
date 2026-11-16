# UI Components Specification

Living specification for frontend component behavior.

## Contents

- [App Shell and Drawer Navigation](#app-shell-and-drawer-navigation)
- [Command Palette](#command-palette)
- [Error Display](#error-display)
- [Overview Tab](#overview-tab)
- [Attention Queue](#attention-queue)
- [Swarm Chip](#swarm-chip)
- [Network View](#network-view)
- [Share Card](#share-card)
- [Share Details](#share-details)
- [Share and Join Forms](#share-and-join-forms)
- [Tickets Tab](#tickets-tab)
- [Peers Tab](#peers-tab)
- [Settings](#settings)
- [Hooks](#hooks)
- [Optimistic Mutations (Cache Policies)](#optimistic-mutations-cache-policies)
- [Rationale](#rationale)

Statements carrying a `*-NNN` ID and the behavior bullets are normative. The
`Rationale` section records why a decision was made; it is not a test contract.

---

## App Shell and Drawer Navigation

The web client wraps every tab in one shell: a shared header banner and the navigation source
(`NAV_ITEMS`, also read by the command palette). The shell has two hosts — the boot shell that
mounts while the startup auth probe is pending, and the app itself — and the drawer contract is
identical in both.

### Boot Sequence

- **UISHELL-001 (MUST).** `#app` renders the boot shell synchronously on mount, before the
  startup auth probe (`resolveStartupAuth()`, see
  `specs/web-infrastructure.md § "Probe-First Auth Gate"`) settles: the header banner with the
  `☰ Menu` trigger, the shared navigation with every section, and a `main` region whose first
  line is the checking status ("Sprawdzanie…").
  `#app` MUST NOT be empty while the probe is pending. Bound test:
  `packages/web/e2e/ui-smoke.spec.mts` § "mobile: the drawer nav renders before the startup
  probe resolves". <!-- invariant: UISHELL-001 -->
- **UISHELL-002 (MUST).** While the probe is pending, deferred content renders disabled instead
  of absent: every navigation item is visible but `disabled`, so the drawer never drops a
  section. Bound test: `packages/web/e2e/ui-smoke.spec.mts` § "mobile: the drawer nav renders
  before the startup probe resolves". <!-- invariant: UISHELL-002 -->
- **UISHELL-003 (MUST).** The app stays fully navigable while the status line still reads
  "Sprawdzanie…": the drawer opens and every nav item is visible, enabled and switches tabs.
  Bound test: `packages/web/e2e/ui-smoke.spec.mts` § "mobile: the drawer opens and navigates
  while the app is still checking". <!-- invariant: UISHELL-003 -->
- **UISHELL-004 (MUST).** When the probe settles, the boot shell unmounts and the probe's screen
  replaces it — `App` for `app`, `AdminTokenGate` for `admin` (the decision itself is
  WEBGATE-001) — so exactly one screen is mounted at a time. Bound test:
  `packages/web/e2e/ui-smoke.spec.mts` § "logs in and lands on Status" (the Status landmark
  exists only in `App`, so the assertion observes the replacement). <!-- invariant: UISHELL-004 -->

While the boot shell is up, its primary actions ("Share a folder", "Add from link") render
disabled — inline in the header at desktop widths and in the `Dodaj` sheet below `lg`
(PRIMACT-003).

### Build Stamp

- **UISHELL-007 (MUST).** The header shows `version (short-sha)` — the first seven characters of
  the commit — as muted text under the app title, and renders no stamp at all while `nodeInfo` is
  still null. A tester reports a problem with a screenshot, so the build has to be in the picture
  rather than behind a menu. Bound test:
  `packages/web/src/client/components/__tests__/AppHeader.test.mts` § "AppHeader build stamp"
  (both the populated and the null case). <!-- invariant: UISHELL-007 -->

### Header and Navigation Source

- **UISHELL-005 (MUST).** The boot shell and the app share one header and one navigation source
  (`AppHeader` + `AppNav` over `NAV_ITEMS`): the trigger's accessible name and `aria-controls`
  target, the nav landmark and the item list are identical in both phases. Bound tests:
  `packages/web/e2e/ui-smoke.spec.mts` § "mobile: the drawer nav renders before the startup
  probe resolves"; `packages/web/src/client/components/__tests__/AppNav.test.mts` § "renders one
  button per shared navigation item". <!-- invariant: UISHELL-005 -->

### Drawer Behavior

- **NAVDRAW-001 (MUST).** Below the `lg` (1024px) breakpoint the `☰ Menu` trigger toggles the
  drawer and reflects the state in `aria-expanded`. Bound test:
  `packages/web/e2e/ui-smoke.spec.mts` § "mobile: menu button opens the drawer with focus on the
  current item". <!-- invariant: NAVDRAW-001 -->
- **NAVDRAW-002 (MUST).** At desktop widths the navigation is visible without a menu trigger —
  the trigger is hidden. Bound test: `packages/web/e2e/ui-smoke.spec.mts` § "desktop: nav is
  visible without a menu button". <!-- invariant: NAVDRAW-002 -->
- **NAVDRAW-003 (MUST).** While the drawer is open, `main` carries the `inert` attribute (the
  background is unreachable) and focus lands on the current nav item. Bound tests:
  `packages/web/e2e/ui-smoke.spec.mts` § "mobile: menu button opens the drawer with focus on the
  current item"; `packages/web/src/client/components/__tests__/AppNav.test.mts` § "focuses the
  current item when the drawer is open". <!-- invariant: NAVDRAW-003 -->
- **NAVDRAW-004 (MUST).** `Escape` closes the drawer and returns focus to the `☰ Menu` trigger;
  while the drawer is closed, the drawer ignores `Escape`. Bound tests:
  `packages/web/e2e/ui-smoke.spec.mts` § "mobile: Escape, scrim and item selection close the
  drawer and return focus"; `packages/web/src/client/components/__tests__/AppNav.test.mts` §
  "closes on Escape while open" and § "does not handle Escape while closed". <!-- invariant: NAVDRAW-004 -->
- **NAVDRAW-005 (MUST).** The scrim (a "Close menu" button behind the drawer) closes the drawer.
  Bound tests: `packages/web/e2e/ui-smoke.spec.mts` § "mobile: Escape, scrim and item selection
  close the drawer and return focus"; `packages/web/src/client/components/__tests__/AppNav.test.mts`
  § "closes when the scrim is clicked". <!-- invariant: NAVDRAW-005 -->
- **NAVDRAW-006 (MUST).** Clicking a nav item while the drawer is open switches the tab, closes
  the drawer and returns focus to the trigger; with the drawer closed the click only switches
  tabs. Bound tests: `packages/web/e2e/ui-smoke.spec.mts` § "mobile: Escape, scrim and item
  selection close the drawer and return focus";
  `packages/web/src/client/components/__tests__/AppNav.test.mts` § "selects a tab and closes the
  drawer when an item is clicked" and § "selects a tab without closing while the drawer is
  closed". <!-- invariant: NAVDRAW-006 -->
- **NAVDRAW-007 (MUST).** The navigation is a `navigation` landmark labelled "Main navigation"
  and exactly one item carries `aria-current="page"`. Bound tests:
  `packages/web/src/client/components/__tests__/AppNav.test.mts` § "sets aria-current on exactly
  one item"; `packages/web/e2e/ui-smoke.spec.mts` § "desktop: nav is visible without a menu
  button". <!-- invariant: NAVDRAW-007 -->

Resizing from the drawer breakpoint to desktop closes the drawer. A disabled nav item is styled
muted with the default cursor (`packages/web/src/client/tailwind.css`, `.nav-item:disabled`).

### Header Compactness

- **HEADER-001 (MUST).** The header renders as one `--header-h` (56px) row at every viewport: the
  brand stays on one line and no button label wraps, so at 390px the header measures at most 57px
  including its border. Bound test: `packages/web/e2e/ui-smoke.spec.mts` § "the header stays
  within one 57px row". <!-- invariant: HEADER-001 -->

### Primary Action Entry Point

Below the `lg` (1024px) breakpoint the two primary actions leave the header: a fixed `Dodaj` button
opens a two-item sheet, exactly the layout model's entry point. At desktop widths the header
carries the same two actions inline.

- **PRIMACT-001 (MUST).** Below `lg` the primary actions ("Udostępnij folder", "Dodaj z linku") are
  reachable only through the `Dodaj` sheet, and the sheet's items carry exactly the labels of the
  desktop header actions. Bound tests:
  `packages/web/src/client/components/__tests__/PrimaryActionFab.test.mts` § "starts closed with
  both primary actions hidden" and § "opens the sheet with the two primary actions". <!-- invariant: PRIMACT-001 -->
- **PRIMACT-002 (MUST).** Choosing a sheet action opens its dialog and returns focus to the `Dodaj`
  entry point; `Escape` and a press outside the sheet close it with the same focus return. Bound
  tests: `packages/web/src/client/components/__tests__/PrimaryActionFab.test.mts` § "launches the
  chosen action and returns focus to the add entry point" and § "closes the sheet on Escape and
  keeps focus on the add entry point". <!-- invariant: PRIMACT-002 -->
- **PRIMACT-003 (MUST).** While the boot shell is up, the sheet's actions render disabled (present
  but not activatable) while the entry point itself still opens the sheet. Bound test:
  `packages/web/src/client/components/__tests__/PrimaryActionFab.test.mts` § "renders the sheet
  actions disabled while the shell is still checking". <!-- invariant: PRIMACT-003 -->

### Tap Targets

- **TAP-001 (MUST).** Every nav item is at least 44px tall on every pointer (the owner's 2026-10-29
  decision, strictest direction of the Story 80/Story 82 criteria); every other interactive control
  is at least 44x44 in touch layouts and at least 40x40 on fine pointers. Bound test:
  `packages/web/e2e/ui-smoke.spec.mts` § "interactive targets meet the tap contract". <!-- invariant: TAP-001 -->

### Spec Links

- Startup probe and the `app`/`admin` screen decision: see `specs/web-infrastructure.md § "Probe-First Auth Gate"`.

---

## Command Palette

The command palette provides keyboard-driven navigation and actions.

### Visibility and Toggle

- The palette is hidden by default.
- `Ctrl+K` opens the palette; pressing `Ctrl+K` again closes it.
- Clicking the overlay backdrop closes the palette.
- Running any command closes the palette automatically.

### Filtering and Actions

- When open, all registered command actions are displayed.
- Typing in the input filters commands by text match.
- Navigation commands invoke the `onNavigate` callback.
- "Share a Folder" invokes `onOpenCreate`.
- "Join Shared Folder" invokes `onOpenJoin`.

---

## Error Display

A reusable error component for displaying error states.

- Renders the provided error message text.
- Displays a warning icon alongside the message.

### Page-Level Error Surface

- **ERRSURF-001 (MUST).** A failed folder-list read reaches the page-level error banner, with the
  message the API client produced, instead of leaving the page rendering an empty folder list.
  The home page's folder poll lives in `useHomeSummary`, so the summary store reports the failure
  and the shell renders it. A failed mutation message is also shown, and the read wins when both
  are set. Bound tests: `packages/web/src/client/home/homeSummaryStore.test.mts` § "reports a
  failed folder read instead of an empty list" and § "clears the folder error on the next
  successful read". <!-- invariant: ERRSURF-001 -->

---

## Overview Tab

Dashboard tab: a status summary first, then the user's folders, then device internals.

### Status Line

- The first element on the tab is a status line with the online state, the folder count and the
  pending invite count, plus the action that opens the network view.

### My Folders

- Lists at most three of the user's folders, each with its name, its swarm chip and its access
  badge; the name opens the folder details.
- A "All folders" action opens the full folder list.
- When there are no folders, shows the shared empty-state title.

### This Device

- Renders the "This device" heading; technical details (Device ID, relay, addresses, watchers)
  sit inside a `<details>` element collapsed by default.
- When `nodeInfoError` is set, shows the error message inside the details.
- When neither is available, shows a "fetching" loading message inside the details.

### Empty and Degraded States

- **HOME-001 (MUST).** A reachable node that owns no folders renders the fresh-node block — a
  heading, one sentence and the two primary actions ("Udostępnij folder", "Dodaj z linku") —
  instead of an empty folder list. A node that has not answered renders the degraded banner
  instead: the fresh-node block is a state of a reachable node, never of an unknown one. Bound
  test: `packages/web/src/client/components/__tests__/OverviewTab.test.mts` § "offers the two
  primary actions on a fresh node" and § "keeps the fresh-node state off a node that never
  answered". <!-- invariant: HOME-001 -->
- **HOME-002 (MUST).** While the node is unreachable the tab renders a banner naming the time of
  the last successful poll, keeps the last known rows on screen, and disables no control it can
  still serve locally. Bound test: `packages/web/src/client/components/__tests__/OverviewTab.test.mts`
  § "shows a degraded banner naming the last known state". <!-- invariant: HOME-002 -->
- **HOME-003 (MUST).** A node that owns folders but has no device with access renders a banner
  saying so above the folder list; the banner disappears as soon as any folder reports a device.
  Bound test: `packages/web/src/client/components/__tests__/OverviewTab.test.mts` § "shows the
  no-devices banner when the node owns folders but no device is connected" and § "hides the
  no-devices banner once a device has access". <!-- invariant: HOME-003 -->

---

## Attention Queue

The queue above the folder list answers "does anything need me?" and stays empty when nothing
does. It is derived client-side from the folder list, the per-folder conflict and sync-progress
reports, and the issued-invite list; it adds no endpoint.

### Contents

- **ATTN-001 (MUST).** The queue renders above the folder list and carries one row per cause: a
  folder with sync conflicts (with the conflict count), a folder whose sync reports `isError`
  (with the backend message), a folder whose sync stopped advancing, and an invite that expires
  inside the window. Each row names its folder and offers exactly one action — `Rozwiąż` for
  conflicts, `Sprawdź` for a sync error or a stall, `Pokaż` for an invite. Bound tests:
  `packages/web/src/client/home/attentionQueue.test.mts` § "reports one conflict row per folder
  with its count, even when the folder is not rendered" and § "reports a sync error with the
  backend message"; `packages/web/src/client/components/__tests__/OverviewTab.test.mts` § "renders
  the attention queue above the folder list". <!-- invariant: ATTN-001 -->
- **ATTN-002 (MUST).** An empty queue draws nothing at all — no container, no border, no "all
  good" card, no heading. Bound tests: `packages/web/src/client/components/__tests__/AttentionQueue.test.mts`
  § "renders nothing when the queue is empty"; `packages/web/src/client/components/__tests__/OverviewTab.test.mts`
  § "draws no queue at all when nothing needs attention". <!-- invariant: ATTN-002 -->
- **ATTN-003 (MUST).** A conflict or a sync error on any folder reaches the queue without that
  folder being open, and without the folder being one of the three rows the home page renders.
  Bound test: `packages/web/src/client/home/attentionQueue.test.mts` § "reports one conflict row
  per folder with its count, even when the folder is not rendered". <!-- invariant: ATTN-003 -->
- **ATTN-004 (MUST).** The queue announces its size through exactly one polite live region whose
  text is a function of the item count alone, so a re-render with the same count is silent. Bound
  test: `packages/web/src/client/components/__tests__/AttentionQueue.test.mts` § "announces the
  total through one polite status element" and § "keeps the live text a function of the count
  only, so a re-render of the same count is silent". <!-- invariant: ATTN-004 -->
- **ATTN-005 (MUST).** Home-page polling stays under 3 requests per second with 20 folders, and
  stops entirely while the tab is hidden. Bound tests: `packages/web/src/client/home/homeSummaryStore.test.mts`
  § "keeps the worst-case rate under 3 req/s at 20 folders", § "pauses every poll while the tab is
  hidden" and § "stops polling when the summary is not active". <!-- invariant: ATTN-005 -->
- **ATTN-006 (MUST).** Folders are ordered by their latest activity event, newest first; folders
  with no activity keep their incoming order after the rest. Bound test:
  `packages/web/src/client/home/attentionQueue.test.mts` § "orderSharesByActivity". <!-- invariant: ATTN-006 -->

### Thresholds

The queue's windows come from `specs/personas.md` § "Attention Queue Thresholds" and
`specs/sync-reconciliation.md` § "Watcher Restoration on Startup", never from a local constant
chosen at the call site:

| Cause                  | Enters the queue                                                                                                                           | Source                                                 |
| ---------------------- | ------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------ |
| Conflict               | immediately, one row per folder with the count                                                                                             | personas § "Attention Queue Thresholds"                |
| Sync error (`isError`) | immediately, with the backend message                                                                                                      | personas § "Attention Queue Thresholds"                |
| Stall                  | when a non-terminal phase's `updatedAt` is older than 300 s — the supervisor's own rebuild ceiling, past which recovery has been attempted | sync-reconciliation § "Watcher Restoration on Startup" |
| Invite                 | when it expires within 48 h; an invite with no expiry never enters                                                                         | personas § "Attention Queue Thresholds"                |
| Row cap                | five rows plus `+N`                                                                                                                        | personas § "Attention Queue Thresholds"                |

An offline device does not enter the queue in phase 1: the API carries no last-seen timestamp, so
the 24 h rule in the personas spec waits for the overview endpoint.

---

## Swarm Chip

A compact per-folder status pill in the folder rows.

- **SWARM-001 (MUST).** The chip reports the folder's device count, how many of them have a known
  transport (`●`) against how many are authorized but unconfirmed (`○`), the aggregate transfer
  direction (`▲` upload, `▼` download, `⇅` two-way, `—` idle) and the aggregate connection path
  (`⇄` direct, `↻` relay, `?` unknown). Bound tests:
  `packages/web/src/client/home/swarmSummary.test.mts` § "counts a known transport as connected
  and an unknown one as authorized only" and § "aggregates direction: any upload plus any download
  is two-way"; `packages/web/src/client/components/__tests__/SwarmChip.test.mts` § "draws filled
  and hollow dots for connected and authorized devices". <!-- invariant: SWARM-001 -->
- **SWARM-002 (MUST).** Every glyph is decoration over text: the chip carries an accessible name
  that spells out the folder, the device count, the connected count, the direction and the path,
  and a folder with no devices shows words rather than an empty dot run. Colour is never the only
  signal. Bound tests: `packages/web/src/client/components/__tests__/SwarmChip.test.mts` § "spells
  every dimension out in the accessible name", § "says so when the folder has no devices" and §
  "never relies on colour: the visible text names the state". <!-- invariant: SWARM-002 -->
- **SWARM-003 (MUST).** Direction and path glyphs are disjoint sets, so a reader can tell which
  dimension a glyph belongs to. Bound test: `packages/web/src/client/home/swarmSummary.test.mts`
  § "never reuses a glyph between the two dimensions". <!-- invariant: SWARM-003 -->

---

## Network View

The `Sieć` tab: one row per folder with its role, devices, direction, sync state and last
activity, reachable from the health line and from the command palette.

- **NETVIEW-001 (MUST).** The view renders a real `<table>` at `md` and above and a list below it,
  with the same fields in both: folder, role, devices, direction, sync and last activity. The role
  is derived from the joined-invite list. There is no byte, rate, ETA or ratio column — the peer
  payload carries no counters and throughput is never derived from item counts. Bound tests:
  `packages/web/src/client/components/__tests__/NetworkView.test.mts` § "renders a real table with
  the six columns and no throughput column", § "renders a list for the mobile layout with the same
  fields" and § "derives the role from the joined-invite list". <!-- invariant: NETVIEW-001 -->
- **NETVIEW-002 (MUST).** Each row expands through a control carrying `aria-expanded` and
  `aria-controls`, revealing the folder's sync status and its device list. The device list is
  read-only here: no revoke control is offered outside the folder details. Bound tests:
  `packages/web/src/client/components/__tests__/NetworkView.test.mts` § "starts collapsed with
  aria-expanded=false", § "expands a row into the sync status and the device list", § "points
  aria-controls at the region it expands" and § "offers no revoke control in the read-only device
  list". <!-- invariant: NETVIEW-002 -->
- **NETVIEW-003 (MUST).** A folder with no activity and a folder with no devices each say so in
  words rather than rendering an empty cell. Bound tests:
  `packages/web/src/client/components/__tests__/NetworkView.test.mts` § "says so when a folder has
  no activity" and § "shows the device count, direction and sync state per folder". <!-- invariant: NETVIEW-003 -->

### Spec Links

- Queue thresholds: see `specs/personas.md § "Attention Queue Thresholds"`.
- Stall ceiling: see `specs/sync-reconciliation.md § "Watcher Restoration on Startup"`.
- Progress snapshot lifetime: see `specs/sync-reconciliation.md § "Sync Progress Reporting"` (SYNC-014).

---

## Share Card

Displays a single shared folder with access badge and actions.

### Layout

- Order on the card: name with access badge, then root path, then the share ID row, then actions.
  The full share ID is not shown on the card (it lives in the folder details view).

### Share Card Presentation

- **CARD-001 (MUST).** The root path wraps inside the card (`.wrap-anywhere`): the full tail stays
  visible and the card causes no horizontal overflow at 390px. Bound test:
  `packages/web/e2e/ui-smoke.spec.mts` § "mobile: a long-path share card wraps the path and
  truncates the share ID". <!-- invariant: CARD-001 -->
- **CARD-002 (MUST).** The share ID renders truncated with an ellipsis (`shortId()` in a
  `.mono-truncate` element) and the full ID is never rendered on the card; a "Copy ID" control
  beside it puts the full ID on the clipboard. Bound test: `packages/web/e2e/ui-smoke.spec.mts` §
  "mobile: a long-path share card wraps the path and truncates the share ID". <!-- invariant: CARD-002 -->
- **CARD-003 (MUST).** The folder-details view renders the full folder ID and carries a "Copy ID"
  control that puts the full ID on the clipboard. Bound test:
  `packages/web/e2e/ui-smoke.spec.mts` § "the folder details view copies the full folder ID". <!-- invariant: CARD-003 -->
- **CARD-004 (MUST).** Compact list rows that show identifiers render them truncated with an
  ellipsis (`.mono-truncate`) and cause no horizontal overflow at 390px. Bound test:
  `packages/web/e2e/ui-smoke.spec.mts` § "mobile: compact rows truncate IDs with an ellipsis". <!-- invariant: CARD-004 -->

### Capability Badge

- Shows "Can edit" badge (green) when `capability` is `Write`.
- Shows "View only" badge (neutral) when `capability` is `Read`.

### Conflict Badge

- When `conflictCount` is greater than zero, displays a danger-styled badge with the count and "conflict(s)" label.
- When `conflictCount` is zero or not provided, no conflict badge is shown.

### Actions

- "Invite" and "Details" buttons both invoke `onViewDetails`.

---

## Share Details

Modal for managing a specific shared folder.

### Download Selection

The detail view carries a **Download selection** section for a joined Space: the manifest as a
tree with one row per path, each stating what the effective selection does with it. The payload is
`GET /api/shares/{id}/selection`, whose `manifest` array carries one row per path with its
`kind` (`mirrored` / `available` / `freed`), the effective `state`, the deciding `rule`, whether
that rule was inherited from an ancestor, and the published `sizeBytes` when the manifest carries
one.

A folder row states one of four things, because a checkbox has two states and the feature has
more. The label carries the meaning; a bare tick cannot.

- **SELTREE-001 (MUST).** A folder row states **whole folder** when a `+ folder/` rule covers it,
  **files only** when every selected child carries its own `+ path` rule and nothing else,
  **not mirrored** when nothing below it is selected, and **exception** when a `-` rule carves it
  out of a whole parent. Each state carries the consequence in words: a whole folder says files
  added later land on disk with no action, files-only says a file published beside them stays off
  disk, an exception states the bytes it keeps off disk, and not-mirrored says nothing below it
  downloads. A row whose deciding rule named an ancestor says which rule it inherits. Bound tests:
  `packages/web/src/client/home/selectionTree.test.mts` § "reports a folder a directory rule
  covers as whole", § "reports individually ticked files as files only, not whole", § "reports a
  folder with nothing selected as not mirrored" and § "reports the exception with the bytes it
  keeps off disk"; `packages/web/src/client/components/__tests__/SelectionTreePanel.test.mts` §
  "renders a whole folder with what a tick means for later files", § "renders an exception with
  the bytes it keeps off disk", § "renders a not-mirrored folder so the choice is
  distinguishable", § "renders a files-only folder with its count and consequence" and § "marks an
  inherited row with the rule it inherits". <!-- invariant: SELTREE-001 -->
- **SELTREE-002 (MUST).** Ticking a folder writes one `+ folder/` rule; unticking it removes that
  rule. Unticking a folder a `+` ancestor covers writes a `- folder/` exception instead of removing
  the ancestor's rule, because removing it would drop the folder's siblings too. The generated file
  is shown live beside the tree. Bound tests: `packages/web/src/client/home/selectionTree.test.mts`
  § "writes one folder rule when a folder is ticked", § "writes an exception when a child of a
  whole folder is unticked", § "drops the exception rule when an exception is ticked back on" and §
  "leaves a sibling's rule alone when a folder is unticked";
  `packages/web/src/client/components/__tests__/SelectionTreePanel.test.mts` § "writes a folder
  rule when a folder is ticked". <!-- invariant: SELTREE-002 -->
- **SELTREE-003 (MUST).** Ticking individual files inside an unticked folder writes one `+ path`
  rule per file, so the folder reads files-only and a file published beside them stays off disk.
  Unticking a file a whole-folder rule covers writes a `- path` exception. Bound tests:
  `packages/web/src/client/home/selectionTree.test.mts` § "writes one path rule per file when a
  file is ticked", § "writes an exception when a file under a whole folder is unticked" and §
  "removes only that file's rule when it is unticked";
  `packages/web/src/client/components/__tests__/SelectionTreePanel.test.mts` § "writes one path
  rule per file when a loose file is ticked". <!-- invariant: SELTREE-003 -->
- **SELTREE-004 (MUST).** The surface shows both panes side by side and never hides one: the
  download pane for a joined Space and the publish pane for a write Space. The pane that does not
  apply renders disabled with a reason string rather than disappearing, and the publish pane
  carries no rule list — the `.kinhiveignore` endpoint it would need does not exist. Bound test:
  `packages/web/e2e/ui-smoke.spec.mts` § "a joined folder's details render the download selection
  tree with both panes". <!-- invariant: SELTREE-004 -->
- **SELTREE-005 (MUST).** Saving calls `PUT /api/shares/{id}/selection` and states the plan effect
  the response reports — how many paths start and stop downloading, plus the first few of them — so
  the user sees the consequence rather than discovering it on the next cycle. A pre-write preview
  is not offered: the handler writes atomically and then diffs, and with no manifest list on the
  client there is nothing to diff against before the call. <!-- invariant: SELTREE-005 -->
- **SELTREE-006 (MUST).** A selection file that does not parse shows the reported line and disables
  saving, leaving the stored file untouched. Bound test:
  `packages/web/src/client/components/__tests__/SelectionTreePanel.test.mts` § "shows the parse
  error and disables saving". <!-- invariant: SELTREE-006 -->
- **SELTREE-007 (MUST).** A manifest path with no published size renders without one instead of
  showing a placeholder number. Bound tests:
  `packages/web/src/client/home/selectionTree.test.mts` § "renders a path with no size without
  inventing one"; `packages/web/src/client/components/__tests__/SelectionTreePanel.test.mts` §
  "renders a path with no size without inventing one". <!-- invariant: SELTREE-007 -->

### Sync Conflicts

- Loads sync conflicts for the share from `GET /api/shareConflicts?shareId=X`.
- When conflicts exist, displays a count heading and a list of conflict items.
- Each conflict item shows `relativePath`, `details`, and a `kind` badge.
- Conflict list refreshes on the same 2-second polling interval as peer/sync data.
- When no conflicts exist, the conflict section is hidden.

---

## Share and Join Forms

### Mount Quick Select

The create-share and join-share forms render path suggestions above their path field: one
button per writable directory mount (`isDirectoryMount`, backed by the mounts API's
`isDirectory` flag); file mounts, read-only mounts and an empty mount list render no
suggestions, and clicking a suggestion selects its path (`onSelectPath`). Bound tests:
`packages/web/src/client/components/__tests__/MountQuickSelect.test.mts`
(`offers only directories as suggestions`, `excludes read-only mounts`,
`selects the clicked suggestion path`).

---

## Tickets Tab

Displays the issued invites with management actions.

### Layout

- Invites are grouped under a heading per folder, in first-appearance order.
- Shows empty-state messages when no invites exist.
- Shows error messages when invite data cannot be loaded.

### Issued Invites

- Each invite row shows its mode (view-only or edit), a status pill (Active / Used / Turned off),
  its reuse policy, and a truncated ticket reference.
- A single-use invite never shows a use count.
- Each invite has a "Turn off link" button, enabled while the invite is `pending` or `claimed` (the
  states revocation is valid from — `specs/ticket-lifecycle.md § "Ticket Revocation"`), and disabled
  once the invite is `expired` or `revoked`.
- Clicking "Turn off link" invokes the `onRevokeTicket` callback with the ticket ID.

### Spec Links

- Ticket display and revocation: see `specs/ticket-lifecycle.md § "Ticket Revocation"`.

---

## Peers Tab

Displays connected peers with revocation controls.

### Layout

- Renders a heading for the peers section.
- Shows loading state while peers are being fetched.
- Shows error messages when peer data fails to load.
- Shows empty-state message when no peers are connected.

### Peer Entries

- Renders an entry for each connected peer.
- Each peer entry includes a "Revoke" button.
- Clicking "Revoke" invokes the `onRevokePeer` callback.
- **PEERTAB-001 (MUST).** A revoked peer disappears from the list without the user leaving and
  re-entering the tab. The list the tab renders belongs to `useHomeSummary`, whose fast poll is
  paused while the People tab is open, so the revoke re-reads that list itself. Bound tests:
  `packages/web/src/client/home/homeSummaryStore.test.mts` § "re-reads the peer list on demand"
  and § "reports a failed peer read instead of an empty list". <!-- invariant: PEERTAB-001 -->
- **PEERTAB-002 (MUST).** A device row renders the name the operator gave it (`displayName`) when
  one is set and the short id (`<first 10>...<last 4>`) otherwise; the full 64-character id is
  never rendered. The name is local to this device and is edited in place: the row carries a
  rename control that saves the new name and re-reads the list without leaving the tab or
  reloading the page. Bound tests: `packages/web/src/client/components/__tests__/PeersTab.test.mts`
  § "renders the display name and falls back to the short id" and § "renames a peer without
  leaving the tab". <!-- invariant: PEERTAB-002 -->
- **PEERTAB-003 (MUST).** A device row renders the trust view for that peer: the Spaces granted,
  named by their display name where the listing knows one and by a short id otherwise, grouped by
  the bundle that created each group (a creation-time grant is labelled by its `new-space:`
  bundle, an edge granted on its own reads as a single grant), a checkbox carrying the per-peer
  creation-time default, and a revoke control per bundle that removes exactly that bundle's edges.
  Flipping the checkbox stores the default; the create-folder dialog lists the devices that will be
  granted before the folder is confirmed. Bound tests:
  `packages/web/src/client/components/__tests__/PeersTab.test.mts` § "renders the granted Spaces,
  their bundle and the creation-time default", § "stores the creation-time default when the toggle
  is flipped" and § "revokes a whole bundle from the peer row". <!-- invariant: PEERTAB-003 -->

### Spec Links

- Peer revocation enforces whitelist: see `specs/authorization.md § "Whitelist Enforcement"`.
- A device name is local to this device and never travels on the wire: see
  `specs/authorization.md § "Peer Labels"`.

---

## Settings

The Settings view hosts the "Locations" section with the folder locations visible to this device.

### Layout

- Renders the "Locations" heading.
- Shows loading state while locations are being fetched.
- Shows error messages when location data fails to load.
- Shows empty-state message when no directory locations exist.

### Location Entries

- Lists directory locations only; file bind mounts are never listed.
- Each entry shows its target path and a read-only/read-write badge.
- Device paths (source and filesystem type) sit behind a `<details>` element collapsed by default.

### Diagnostics Export

- **UISHELL-006 (MUST).** Settings renders an "Export diagnostics" action that fetches
  `/api/diagnostics/bundle` as a binary response and saves it under the filename the response
  names. It MUST NOT go through the JSON `request()` helper, which zod-validates every body and
  would reject a zip. One action, one file: a tester never types a command. Bound test:
  `packages/web/src/client/components/__tests__/SettingsTab.test.mts` § "SettingsTab diagnostics
  export" (one request, one saved file; a failed fetch saves nothing and reports the failure). <!-- invariant: UISHELL-006 -->

---

## Hooks

Custom hooks encapsulate data-fetching and mutation logic for each domain entity.

### useShares

- `refreshShares` populates the shares list on success.
- `refreshShares` sets `lastError` on failure.
- `createShare` calls the API then refreshes the shares list.
- `createShare` sets `lastError` and rethrows on API failure.
- `joinShare` passes the invite string to the backend unchanged.
- `joinShare` works without a root path.
- `removeShare` calls the API then refreshes the list.
- `removeShare` sets `lastError` and rethrows on failure.

### useTickets

- `refreshTickets` fetches both issued and joined tickets in parallel.
- `refreshTickets` sets error when either fetch fails.
- `revokeIssuedTicket` calls the API then refreshes.
- `revokeIssuedTicket` sets error on failure.

### usePeers

- `refreshPeers` populates peers and clears loading state.
- `refreshPeers` sets error and clears loading on failure.
- `revokePeer` calls the API then refreshes.
- `revokePeer` sets error on failure.

### useActivity

- `refreshActivity` populates events on success.
- `refreshActivity` sets error on failure.

### useNodeInfo

- `nodeInfo` starts as `null`.
- `refreshNodeInfo` populates info on success.
- `refreshNodeInfo` sets error on failure.

### useMounts

- `refreshMounts` populates mounts and clears loading.
- `refreshMounts` sets error and clears loading on failure.

### Spec Links

- Ticket hooks: see `specs/ticket-lifecycle.md § "Ticket Revocation"`.
- Peer hooks: see `specs/authorization.md § "Peer Revocation"`.

---

## Optimistic Mutations (Cache Policies)

Frontend applies optimistic updates to the cache before server confirmation, with automatic rollback on failure.

### Share Mutations

- `createShare` optimistically inserts the new share; rolls back on API failure.
- `removeShare` optimistically removes the share; persists removal on success.

### Ticket Mutations

- Revoking a ticket optimistically marks it as revoked; rolls back on failure.

### Peer Mutations

- Revoking a peer optimistically removes the peer entry; rolls back on failure.

### Join Mutations

- `joinShare` optimistically adds a joined-ticket entry; rolls back on failure.

### Spec Links

- Ticket mutation: see `specs/ticket-lifecycle.md § "Ticket Revocation"`.

---

## Rationale

### Boot shell

The shell renders synchronously so `#app` is never empty while the startup auth
probe is pending. The header and navigation source are shared between the boot
shell and the app so the drawer cannot drift between phases.

### Primary action placement

Below `lg` the header has no room for two labelled actions, so they move into
the `Dodaj` sheet with one entry point; desktop keeps them inline. Rendering the
sheet actions disabled while the boot shell is up preserves the layout without
allowing an action before auth settles.

### Tap targets

The 44px floor follows the owner's 2026-10-29 decision and is the strictest
direction of the Story 80/Story 82 criteria; fine pointers keep 40x40.

### Optimistic mutations

Cache updates land before the server confirms so the UI stays responsive; each
mutation rolls back on failure rather than inventing a confirmed state.
