# User Story 80: Web UI sizing tokens, unified buttons and mobile overflow fixes

## Status

State: Partial
Readiness: PR #64 merged 2026-10-27. Verified 2026-10-29 against the merged web bundle (master 7067770) in headless Chromium on a local stack at 390x844 (touch) and 1280x900, with a seeded 64-hex share ID and a long root path, plus the `ui-smoke` e2e suite green per project (23 passed desktop / 22 passed mobile; one cross-project parallel flake on "navigates all six tabs" that passes in isolation). Shipped and verified: no horizontal overflow on any tab at either width (was scrollWidth 404 at 390px); action buttons uniformly 44px tall; theme toggle never below 44x44 (208x44 in the wrapped header row below 768px, 44x44 at 1280px); sizing tokens and the `.btn` family with `.action-*` aliases in `tailwind.css`. Open, carried by Story 100: AC2 — zero controls below 44px at 390px (was 7), but the six desktop nav items measure 220x42 at 1280px, which conflicts with Story 82's fine-pointer sizing; AC3 — the brand stays on one line and no button label wraps, but the header measures 181px at 390px against the 57px bound because the two primary actions wrap full-width below 768px (the bound needs the FAB/action-sheet entry point); AC6 — the share card truncates the root path to one ellipsized line instead of wrapping it and renders no share ID at all (Story 84 dropped the row), and `.mono-truncate`/`.wrap-anywhere` ship unused.

## Story

As a Kinhive user on a phone or a narrow browser window, I want the header, buttons and cards to
fit the screen with consistently sized, easy-to-tap controls, so that I can use the app without
sideways scrolling, squashed icons or mis-taps.

## Problem

Measured at a 390px viewport in the UI/UX review (`spdd/analysis/ui-redesign/redesign-proposal.md`,
published on branch `docs/ui-redesign-proposal`):

- **Finding 1 (High) — horizontal overflow.** Document `scrollWidth` is 404 with the header alone and
  512 on the Folders tab, both wider than the 390px viewport. The Join button sits at x=307 with
  w=98, and the share ID `<code>` element does not wrap.
- **Finding 3 (High) — header is 145px tall.** The H1 "Filesharing Control Plane" wraps to 3 lines
  (h=96); action buttons wrap their labels ("Share / a / Folder") and grow to 86x83 and 98x81. The
  `.action-*` classes have no `white-space: nowrap` and the header is `flex justify-between` with no
  wrap strategy.
- **Finding 4 (High) — theme toggle squashed to 18x32.** `.theme-toggle` is `w=2rem` without
  `flex-shrink: 0`, so flex layout crushes it.
- **Finding 6 (Med) — inconsistent control sizes.** `.action-*` buttons are 39-41px, `.action-danger`
  about 35px, quick-select chips 30px, nav buttons 42px, theme toggle 32px. Nothing meets a 44px tap
  target, and the danger action is visually smaller than its siblings.
- Spacing is ad hoc (`p-3`/`p-4`/`p-5 md:p-6`/`md:p-8`); there is no shared gutter or rhythm token,
  even though the colour token layer (`--color-*` in `tailwind.css`) is sound.

## Desired Outcome

- **Sizing and rhythm tokens** in `:root` of `packages/web/src/client/tailwind.css`: a 4px-based
  spacing scale, a single `--gutter` (16px, 24px from 768px), `--tap` (44px), `--header-h` (56px),
  `--radius-control` and `--radius-card`. Header, main and cards share the one gutter; card padding
  and inter-card gaps use the scale.
- **One button system** in `@layer components`: `.btn` with `min-height`/`min-width: var(--tap)`,
  `white-space: nowrap`, `flex-shrink: 0`, visible `:focus-visible` outline, plus `.btn-primary`,
  `.btn-secondary`, `.btn-danger`, `.btn-ghost`, `.btn-icon`. Existing `.action-primary`,
  `.action-secondary`, `.action-danger` stay as selector-list aliases during migration (Tailwind v4
  cannot `@apply` custom component classes). Danger is the same height as other buttons and
  differs by colour only.
- **Chips**: `.chip` at 36px minimum, 44px under `pointer: coarse`.
- **Theme toggle** (`components/ThemeToggle.tsrx`) uses `.btn btn-ghost btn-icon` and renders 44x44.
- **Header** no longer wraps: the "Filesharing Control Plane" subtitle is dropped (brand only) and
  header height is at most `--header-h` plus border at 390px.
- **Overflow fixes at the source**: `min-w-0` on text-bearing flex/grid children, `minmax(0,1fr)`
  grid columns, a `.mono-truncate` utility for share IDs (with the existing copy affordance) and
  `overflow-wrap: anywhere` for paths. `body { overflow-x: clip }` is allowed only as a guard, never
  as the fix.
- **Card actions on mobile** lay out in a 2-column full-width grid; desktop keeps right-aligned
  inline buttons.

## Migration Plan

1. Add the sizing/rhythm tokens and the `.btn` family with `.action-*` aliases to
   `packages/web/src/client/tailwind.css`.
2. Switch `ThemeToggle.tsrx` to `.btn btn-ghost btn-icon`; drop the header subtitle in
   `packages/web/src/client/App.tsrx` and give the header a non-wrapping layout.
3. Apply `min-w-0` / `minmax(0,1fr)` / `.mono-truncate` / `overflow-wrap: anywhere` where findings 1
   measured overflow: header actions in `App.tsrx`, `ShareCard.tsrx`, `ShareDetails.tsrx`,
   `ShareList.tsrx`, `TicketsTab.tsrx`.
4. Replace ad-hoc padding with the gutter and spacing tokens in `App.tsrx` and the tab components.
5. Apply `.chip` to `MountQuickSelect.tsrx`.
6. Rename call sites from `.action-*` to `.btn-*` opportunistically; the aliases are removed in a
   later cleanup once no call site uses them.

## Verification

- e2e: `packages/web/e2e/ui-smoke.spec.mts` (mobile 390 and desktop 1280 projects). The "known UX
  defects" tests for overflow, header height, theme toggle size and control sizes are marked
  `test.fail` and must turn green with this story; drop their `test.fail` markers in the same PR.
- Manual check at 390px and 1280px in light and dark themes: no sideways scroll, no wrapped button
  labels, toggle visibly square.
- `pnpm test:frontend`, `pnpm lint`, `pnpm format:check`, `pnpm build`.

## Risks

- **Visual regressions on desktop** from changing button height (39-41px to 44px) and padding;
  mitigated by checking the 1280 project screenshots.
- **Alias drift**: `.action-*` aliases may linger; tracked as a follow-up cleanup.
- **Masking overflow** with `overflow-x: clip` would hide real layout bugs; the guard is
  explicitly secondary to source fixes.

## Out of Scope

- Navigation drawer and `<nav>` landmark (Story 82).
- Modal behaviour and bottom-sheet layout (Story 81).
- Copy and terminology changes beyond removing the header subtitle (Story 83).
- Overview/Settings restructuring (Story 84).

## Acceptance Criteria

1. [x] **Given** the app at a 390px viewport on every tab
       **When** the page has rendered
       **Then** there is no horizontal overflow (`document.documentElement.scrollWidth <= 390`).
       (verified 2026-10-29: 0px overflow on all six tabs at 390px, also clean at 1280px)

2. [ ] **Given** the app at 390px and at 1280px
       **When** all visible buttons, toggles, chips under `pointer: coarse` and nav items are measured
       **Then** all interactive controls have a tap target of at least 44px in both dimensions.
       (verified 2026-10-29 at 390px: zero controls below 44px; unmet at 1280px — the six desktop
       nav items measure 220x42 per Story 82's fine-pointer sizing; carried by Story 100)

3. [ ] **Given** the header at 390px
       **When** it renders
       **Then** its height is at most 57px, the brand is on one line and no button label wraps.
       (verified 2026-10-29: brand one line and no wrapped labels pass, but the header measures
       181px at 390px — the primary actions wrap full-width below 768px; carried by Story 100)

4. [x] **Given** the theme toggle at any viewport width
       **When** it renders
       **Then** it is at least 44x44 and does not shrink under flex pressure.
       (verified 2026-10-29: 208x44 in the wrapped header row at 390px, 44x44 at 1280px — never
       below 44x44)

5. [x] **Given** primary, secondary and danger buttons in the same row
       **When** they render
       **Then** they have equal height and differ only in colour treatment.
       (verified 2026-10-29: uniform 44px heights across the visible `.action-*` controls)

6. [ ] **Given** a share card with a 64-character share ID or a long path
       **When** it renders at 390px
       **Then** the ID is truncated with an ellipsis (copy still works) and the path wraps inside the card.
       (unmet 2026-10-29: the card truncates the path to one ellipsized line and renders no share ID;
       carried by Story 100)

7. [x] **Given** `tailwind.css`
       **When** this story is done
       **Then** `--gutter`, `--tap`, `--header-h`, `--radius-control`, `--radius-card` and the spacing
       scale are defined in `:root`, and `.btn` plus its variants exist with `.action-*` aliases.
       (verified 2026-10-29 in `tailwind.css`)

8. [x] **Given** `packages/web/e2e/ui-smoke.spec.mts`
       **When** it runs after this story
       **Then** the defect tests for findings 1, 3, 4 and 6 pass without `test.fail`.
       (verified 2026-10-29: no `test.fail` markers remain and the finding 1/4/6 defect tests pass at
       390px and 1280px; the suite never carried a dedicated finding 3 test — that clause lives in
       AC3 and stays open there)
