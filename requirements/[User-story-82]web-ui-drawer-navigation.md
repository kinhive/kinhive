# User Story 82: Drawer navigation with a shared navigation source

## Status

State: Done
Readiness: PR #67 merged 2026-10-28, followed by PR #82 (the boot shell renders the drawer while the startup probe is pending) and PR #83 (the `specs/ui-components.md` app-shell and drawer-navigation chapter). Evidence (2026-10-28, re-run 2026-10-29 against the merged bundle at master 7067770): `AppNav`/`navigation.mts` unit tests (shared items, `aria-current` on exactly one item, focus on open, Escape/scrim/item close) and the `ui-smoke` e2e suite — drawer open with focus on the current item and `<main>` inert, Escape/scrim/item close with focus return, first content below the header at 390px, the labelled `<nav>` landmark with one `aria-current` item, the desktop nav without a menu button, 44px drawer targets on touch, and the boot-shell regression test (23 passed desktop / 22 passed mobile per project run, project skips only).

Progress: Implemented in `navigation.mts` (the single ordered tab list with group labels) and
`components/AppNav.tsrx` (the `<nav aria-label="Main navigation">` shared by both layouts). Below
1024px the nav is an off-canvas left drawer (84vw, max 300px) behind a 44x44 menu button with a
scrim: opening focuses the current item, `<main>` goes `inert`, and Escape, a scrim click or
selecting an item closes the drawer and returns focus to the menu button. At 1024px and above the
same nav renders as a sticky left column without card chrome, grouped Folders / Access with the
Settings slot pinned to the bottom and 40px items on fine pointers; crossing the breakpoint resets
the drawer state. `App.tsrx` and `CommandPalette.tsrx` both consume `navigation.mts` and no tab list
remains in either. Verified by the `AppNav`/`navigation` unit tests and the `ui-smoke` e2e suite
running green (24 passed, 6 project-skips at 1280px and 390px) with the finding 2 `test.fail` marker
removed and the finding 12 defect test added: drawer open/close with focus management and `inert`,
no nav card above the first content at 390px (finding 2), the labelled nav landmark with exactly one
`aria-current="page"` item (finding 12), 44px touch targets and the desktop nav unchanged. The
Status metric row now renders as three columns at every width (the redesign mock's `.stats`
layout) so the finding 2 defect test's landmark clears the fold at 390px once the nav card is gone;
the header keeps its wrapped action rows at 390px (the Share/Join buttons must stay visible there
for the mobile e2e flows) and content starts directly beneath it. A latent share-card overflow (the
card grid item sized to its min-content and spilling its action buttons under the Activity rail) is
fixed at the source with `min-w-0` and a `minmax(0,1fr)` list track, which the functional e2e's
Details clicks require.

## Story

As a Kinhive user on a phone, I want navigation tucked behind a menu button, so that the content
I came for is visible immediately; and as a screen-reader user I want the navigation exposed as a
landmark with the current page announced.

## Problem

From the UI/UX review (`spdd/analysis/ui-redesign/redesign-proposal.md`, published on branch
`docs/ui-redesign-proposal`):

- **Finding 2 (High) — navigation eats the first screen.** At 390px the nav is 6 stacked 332x42
  buttons inside an `aside.panel` card 330px tall; the first content starts at y=507, about 60% of
  the viewport. There is no mobile breakpoint strategy below `xl`.
- **Finding 12 (Low) — no landmark semantics.** The nav has no `<nav>` element and no
  `aria-current` on the active item.
- **Duplicated source of truth.** `packages/web/src/client/App.tsrx` and
  `packages/web/src/client/components/CommandPalette.tsrx` each hardcode the list of tabs, so labels
  and order can drift (and Story 83 would need to edit both).
- On desktop (finding 10 context) the nav card is 728px tall and mostly empty.

## Desired Outcome

- **Single navigation source** `packages/web/src/client/navigation.mts` exporting the ordered items
  (`id: WorkspaceTab`, `label`, optional `group`), consumed by both `App.tsrx` and
  `CommandPalette.tsrx`. `WorkspaceTab` ids are unchanged.
- **New component** `packages/web/src/client/components/AppNav.tsrx` rendering
  `<nav aria-label=...><ul><li><button aria-current="page" when active>`.
- **Below 1024px**: the header shows a 44x44 menu button (`aria-label`, `aria-expanded`,
  `aria-controls` pointing at the nav). The nav is an off-canvas left drawer (84vw, max 300px) with a
  scrim. Opening focuses the current item; Escape, scrim click or selecting an item closes it and
  returns focus to the menu button; `<main>` is `inert` while the drawer is open.
- **At 1024px and above**: the same `<nav>` renders statically as a sticky left column without card
  chrome, items 40px on fine pointers, grouped (Folders / Access), Settings pinned to the bottom.
  Existing desktop navigation behaviour (tab switching, command palette) is preserved.
- First tab content starts directly under the 56px header on mobile.

## Migration Plan

1. Depends on Story 80 (tokens, `.btn`, header height). Create `navigation.mts` and switch
   `CommandPalette.tsrx` to it with no visible change.
2. Create `AppNav.tsrx`; replace the `aside.panel` nav in `App.tsrx` with it at all widths.
3. Add the menu button to the header below 1024px and the drawer/scrim styles in
   `packages/web/src/client/tailwind.css`.
4. Wire open/close state, focus management, Escape and scrim handlers, and `inert` on `<main>`.
5. Labels stay as they are; Story 83 swaps them for dictionary keys in one place (`navigation.mts`).
6. Hash-based routing (`#/folders`) is noted as a later follow-up, not part of this story.

## Verification

- e2e: `packages/web/e2e/ui-smoke.spec.mts`. The "known UX defects" tests for findings 2 and 12
  (content offset on mobile, nav landmark, `aria-current`) are marked `test.fail` and must turn green
  with this story; remove their `test.fail` markers in the same PR. Desktop-project nav tests must
  keep passing.
- Frontend unit tests: `navigation.mts` is the only list consumed by `App.tsrx` and
  `CommandPalette.tsrx`; `AppNav.tsrx` sets `aria-current` on exactly one item.
- Manual keyboard and screen-reader pass at 390px and 1280px.
- `pnpm test:frontend`, `pnpm lint`, `pnpm format:check`, `pnpm build`.

## Risks

- **Focus bugs** (focus lost on close, focus escaping the drawer) are the main a11y risk; covered by
  the focus-return acceptance criterion and e2e.
- **`inert` support** is evergreen-only; acceptable for this app's audience.
- **Breakpoint seam at 1024px**: drawer state must reset when the viewport crosses the breakpoint so
  `<main>` is never left `inert`.
- **Command palette regression** if its item list changes order or ids; guarded by tests.

## Out of Scope

- Renaming tabs and group labels (Story 83).
- Moving Storage under Settings and restructuring Overview (Story 84).
- Bottom tab bar (rejected in the analysis: six destinations exceed the five-tab limit).
- FAB/action sheet for primary actions and URL hash routing (follow-ups).

## Acceptance Criteria

1. [x] **Given** a viewport narrower than 1024px
       **When** the user activates the menu button
       **Then** the nav drawer opens with focus on the current item, the menu button reports
       `aria-expanded="true"` and `<main>` is inert.

2. [x] **Given** the drawer is open on a viewport narrower than 1024px
       **When** the user presses Escape, clicks the scrim, or selects a nav item
       **Then** the drawer closes and focus returns to the menu button (nav reachable via burger with
       Escape and scrim close and focus return).

3. [x] **Given** a 390px viewport with the drawer closed
       **When** any tab renders
       **Then** its first content starts directly below the header (no nav card above it) and there is
       no horizontal overflow.

4. [x] **Given** a viewport of 1024px or wider
       **When** the app renders
       **Then** the nav is visible without a menu button, every tab is reachable in one click and tab
       switching behaves as before (no nav regression at >=1024px).

5. [x] **Given** any viewport
       **When** the accessibility tree is inspected
       **Then** navigation is a `<nav>` landmark with an accessible name and exactly one item carries
       `aria-current="page"`.

6. [x] **Given** the web client source
       **When** this story is done
       **Then** the tab list is defined only in `navigation.mts` and both `App.tsrx` and
       `CommandPalette.tsrx` consume it.

7. [x] **Given** the menu button and drawer items on a touch device
       **When** they are measured
       **Then** each is at least 44px tall.

8. [x] **Given** `packages/web/e2e/ui-smoke.spec.mts`
       **When** it runs after this story
       **Then** the finding 2 and 12 defect tests pass without `test.fail` and desktop nav tests stay green.
