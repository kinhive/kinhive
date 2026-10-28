# User Story 94: Mobile drawer nav unreachable while the app is still checking (live ui-smoke failures)

## Status

State: Implemented
Readiness: Root cause verified against the live hosts 2026-10-28 and fixed; local
`e2e:ui-smoke` green with the change (39 passed, project-skips only) and the live suite
green on both hosts in both projects. Done after merge.

## Story

As a phone-sized viewport user, I want the hamburger drawer to open reliably and take me to every
nav section, so that the app is fully navigable while the status line still says "Sprawdzanie…".

## Problem

The `ui-smoke` suite (mobile project, 390x844) failed deterministically on both live hosts in the
"Known UX defects" group:

- `invite meta shows honest single-use state and status (finding 11)` and
  `locations list only directories and hide device paths behind details (finding 8)` time out
  after 30 s waiting for the nav items `Zaproszenia` / `Lokalizacje` (spec line `goToTab`).
- The failure snapshot shows the banner with the `☰ Menu` button still CLOSED and no drawer
  content in the accessibility tree at all, while the page body renders the Overview normally
  with the status line stuck at "Sprawdzanie…".

Verified mechanism (Playwright traces from the failing runs plus a probe run against both live
hosts):

- The web client mounts its whole UI only after `resolveStartupAuth()` settles — one
  `/api/nodeInfo` probe that takes ~2 s against a live host. Until it settles `#app` is empty:
  no banner, no `☰ Menu` trigger, no navigation of any kind. The app is literally un-navigable
  while it is still checking.
- `openNavIfCollapsed` checked the menu trigger exactly once right after `page.reload()` and
  skipped opening the drawer when the shell was not rendered yet. A closed drawer keeps its nav
  items out of the accessibility tree, so `getByRole` never matches them and `goToTab` waits the
  full timeout against a fully rendered, otherwise usable app — matching the failure snapshots.
- The drawer itself opens and navigates fine once the app is mounted and polling: a probe run
  against both hosts shows `aria-expanded` flipping and every nav item visible and enabled while
  the status line reads "Sprawdzanie…". The desktop flake of finding 11 is the same startup race
  against a slow boot, not a viewport constraint.

## Design

Render the app shell synchronously so the drawer navigation is reachable while the app is still
checking. A boot shell shows the banner (with the `☰ Menu` trigger), the shared navigation source
with every section rendered synchronously, and a checking placeholder; a section whose content is
deferred renders disabled instead of absent. When the startup probe settles, the shell is replaced
by the app (or the admin-token gate). The `ui-smoke` harness waits for the shell before deciding
whether the drawer is collapsed and retries the click until `aria-expanded` flips, so the suite
no longer races the boot.

## Acceptance Criteria

- [x] Given a 390x844 viewport, When the app is still polling ("Sprawdzanie…"), Then clicking `Menu` opens the drawer with every nav item visible and clickable.
- [x] Given the `ui-smoke` mobile project against a live host, When the suite runs, Then findings 8 and 11 reach their assertions instead of timing out in `goToTab`.
- [x] Given the full `ui-smoke` suite against both live hosts, When it completes, Then the run is green apart from tests explicitly marked as known defects.
