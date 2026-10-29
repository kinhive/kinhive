# User Story 100: Story 80 close-out gaps (mobile header height, desktop nav tap height, share-card path and ID)

## Status

State: Defined
Readiness: Ready to implement — small web-only presentation work found while closing out Story 80's
acceptance evidence (measured 2026-10-29 on master 7067770 in headless Chromium at 390px and
1280px). Three of Story 80's acceptance criteria do not match the shipped UI; this card carries
them to a verified end state. The share-ID presentation must respect Story 84's hierarchy cleanup
(the card deliberately dropped the ID row) — see the open presentation note under Design.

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

- **Mobile header**: the two primary actions leave the header at narrow widths (the layout model's
  FAB/action-sheet entry point), bringing the header to the `--header-h` bound. The desktop header
  keeps its inline actions.
- **Nav tap height**: either raise fine-pointer nav items to 44px, or reconcile Story 80's AC2 to
  the pointer-aware contract Story 82 shipped (44px under `pointer: coarse`, 40px on fine
  pointers). The owner picks which contract is canonical before implementation.
- **Share card**: the root path wraps inside the card (`.wrap-anywhere`) so the full tail stays
  visible; where an ID is rendered in compact rows it truncates with `.mono-truncate` plus a copy
  control (`.mono-truncate` was built for exactly this). The folder-details view gains a copy
  control for the full ID; the card itself keeps Story 84's hierarchy (no ID row).

## Acceptance Criteria

1. [ ] **Given** the app at 390px **When** the header renders **Then** its height is at most 57px
       (plus border) and the brand stays on one line with no wrapped button labels.
2. [ ] **Given** the app at 1280px **When** the nav items are measured **Then** they match the
       agreed tap-height contract (44px minimum, or the pointer-aware contract the owner picks
       under Design) and `ui-smoke`'s tap-target test covers the desktop project.
3. [ ] **Given** a share card whose root path is longer than the card at 390px **When** it renders
       **Then** the path wraps inside the card with the full tail visible and no horizontal
       overflow occurs.
4. [ ] **Given** the folder-details view **When** it renders **Then** the folder ID has a copy
       control that puts the full ID on the clipboard.
5. [ ] **Given** compact list rows that show IDs **When** they render at 390px **Then** each ID is
       truncated with an ellipsis and causes no overflow.
6. [ ] **Given** `packages/web/e2e/ui-smoke.spec.mts` **When** it runs **Then** a regression test
       covers the long-path share card at 390px and the suite stays green at 390px and 1280px.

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
