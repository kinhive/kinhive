# User Story 100: Story 80 close-out gaps (mobile header height, desktop nav tap height, share-card path and ID)

## Status

State: Implemented
Readiness: Implemented and verified locally 2026-10-29 (branch stacked on the story-state
refresh, PR `STACKS ON #93`): `ui-smoke` green (45 passed, 11 project-scoped skips) including the
new measurement/regression tests bound to HEADER-001, TAP-001 and CARD-001..004 in
`specs/ui-components.md`. Re-measured in headless Chromium at 390x844 and 1280x900 against a
seeded 64-hex share ID and a long root path: header 57px at both widths (AC1 bound ≤57px), nav
items 220x44 at 1280px and 276x44 in the 390px drawer (AC2: 44px contract on all pointers), the
root path wraps inside the share card with the full tail visible (`scrollWidth == clientWidth`)
and no horizontal overflow (AC3), the share ID renders truncated (`a1b2c3d4...8f90`, full ID
absent from the card) with a Copy ID control that puts the full ID on the clipboard (AC4/AC5),
and compact rows truncate IDs with an ellipsis (AC5). The owner's nav decision (44px on all
pointers) is recorded under Design.

## Story

As a Kinhive user on a phone or a desktop browser,
I want the header to stay compact on narrow screens, every clickable control to be comfortably
tappable, and long folder paths to stay readable in the share card,
so that the app fits the screen without losing information or precision.

## Problem

Story 80 shipped sizing tokens, a unified button system and overflow fixes (merged in PR #64), but
three of its acceptance criteria were never met as written:

1. **Header height at 390px**: measured 181px (Story 80's AC3 asks for at most 57px). The two
   primary actions stay in the header and wrap to full-width rows below 768px, so the header is
   three stacked rows tall. The redesign mock's 56px mobile header (`☰ · Kinhive · theme`)
   assumed the actions move out of the header into a FAB/action-sheet entry point — a follow-up
   that was deferred after Story 82 and never landed.
2. **Desktop nav tap height**: at 1280px the six nav items measure 220x42 (Story 80's AC2 asks for
   at least 44px at 390px and 1280px). Story 82's accepted design chose 40px nav items on fine
   pointers and 44px on touch devices (its own AC7 only binds the touch case), so the two stories'
   criteria conflict; the 390px/touch side is verified clean (zero controls below 44px).
3. **Share-card path and ID presentation**: Story 80's AC6 asks for the share ID truncated with an
   ellipsis plus a copy affordance, and the path wrapping inside the card. What renders (verified
   at 390px and 1280px with a seeded 64-hex-character share ID and a long root path): the card
   shows no ID at all (Story 84's hierarchy cleanup dropped the row) and truncates the root path to
   one line with an ellipsis, losing the path tail — exactly what a NAS-style long path needs to
   stay readable. The `.mono-truncate` and `.wrap-anywhere` utilities from Story 80 ship unused, and
   the folder-details view renders the ID with `break-all` and no copy control for the ID itself.

## Design

- **Mobile header**: the two primary actions leave the header below `lg` (the layout model's
  `Dodaj` FAB with a two-item action sheet), bringing the header to the `--header-h` bound (a
  single 56px row: menu, brand, theme). At `lg` and wider the header keeps its inline actions.
- **Nav tap height (RESOLVED 2026-10-29 — owner decision, delegated):** nav items are 44px tall
  on ALL pointers. This settles the Story 80 AC2 vs Story 82 fine-pointer (40px) contradiction in
  the strict direction for the nav; other controls keep Story 82's 40px fine-pointer floor. The
  fine-pointer 40px override is removed, and `ui-smoke`'s tap-target test enforces 44px for
  `.nav-item` on every project while other controls keep the 40px fine-pointer contract.
- **Share card**: the root path wraps inside the card (`.wrap-anywhere`) so the full tail stays
  visible. The share ID is presented as a compact truncated row (`.mono-truncate`, `shortId`)
  with a Copy ID control that copies the full ID (Story 80 AC6); this restores the ID row Story 84
  dropped, in truncated form so the hierarchy gain is kept. The folder-details view keeps the full
  ID and gains a Copy ID control for it. `.mono-truncate` and `.wrap-anywhere` are both used now.

## Acceptance Criteria

1. [x] **Given** the app at 390px **When** the header renders **Then** its height is at most 57px
       (plus border) and the brand stays on one line with no wrapped button labels. — measured
       57px at 390px; bound by `ui-smoke` "the header stays within one 57px row" [HEADER-001].
2. [x] **Given** the app at 1280px **When** the nav items are measured **Then** they match the
       agreed tap-height contract (44px minimum, or the pointer-aware contract the owner picks
       under Design) and `ui-smoke`'s tap-target test covers the desktop project. — owner picked
       44px on all pointers; measured 220x44 at 1280px and 276x44 in the 390px drawer;
       "interactive targets meet the tap contract" enforces 44px for `.nav-item` on both projects
       [TAP-001].
3. [x] **Given** a share card whose root path is longer than the card at 390px **When** it renders
       **Then** the path wraps inside the card with the full tail visible and no horizontal
       overflow occurs. — `scrollWidth == clientWidth` with the tail visible and 0px page
       overflow at 390px and 1280px [CARD-001, CARD-002].
4. [x] **Given** the folder-details view **When** it renders **Then** the folder ID has a copy
       control that puts the full ID on the clipboard. — Copy ID control added and verified by
       clipboard stub in `ui-smoke` [CARD-003].
5. [x] **Given** compact list rows that show IDs **When** they render at 390px **Then** each ID is
       truncated with an ellipsis and causes no overflow. — share-card ID row shows
       `a1b2c3d4...8f90` (full ID absent) and compact ticket rows truncate via `.mono-truncate`
       [CARD-002, CARD-004].
6. [x] **Given** `packages/web/e2e/ui-smoke.spec.mts` **When** it runs **Then** a regression test
       covers the long-path share card at 390px and the suite stays green at 390px and 1280px. —
       45 passed / 11 project-scoped skips locally 2026-10-29 (desktop 1280x900 + mobile 390x844).

## Risks

- Moving the primary actions out of the mobile header touches the app's main entry point; the
  command palette and keyboard paths must keep working.
- Reconciling Story 80's AC2 downward (pointer-aware contract) needs an explicit owner decision —
  it changes an accepted criterion, not just code.

## Dependencies

- Story 80 (sizing tokens, control sizing) — merged (PR #64), partially verified; see its Status.
- Story 82 (drawer navigation) — merged (PR #67); its fine-pointer nav sizing is the current
  baseline.
- Story 84 (information hierarchy) — merged; its share-card layout (no ID row) must be preserved.
