# User Story 104: ui-smoke waits for app readiness before clicking navigation

## Status

State: Defined
Readiness: Ready to take. Measured on the live two-host edge (2026-10-30, master `2ba746f`): the full `ui-smoke` run on host-b failed 1 of 45 (mobile, `locations list only directories and hide device paths behind details (finding 8)`) while the same test passed 3 of 3 immediately afterwards (2.6 s each); host-a passed 45 of 45 in the same run. The parent session saw the same class of failure on `mobile: a long-path share card wraps the path and truncates the share ID` (1 of 6 failed on host-b). Test-only change, no product code.

## Story

As a maintainer running `ui-smoke` against the deployed hosts,
I want the suite to wait until the app shell has finished booting before it clicks navigation,
so that a slow HTTPS edge cannot turn a healthy deploy into a red smoke run.

## Problem

`openApp` / `openNavIfCollapsed` in `packages/web/e2e/ui-smoke.spec.mts` click the Menu toggle and
then a nav item while the compact boot header ("Sprawdzanie…") can still be up. When the edge
serves the bundle slower than the test's first clicks, the drawer toggle fires before the nav is
rendered, the nav item never appears and the click times out at 60 s; the assertions never run.
Locally the bundle is instant and the race never bites. Failure snapshots show the boot shell
still present with the drawer closed.

## Design

- `openApp` awaits the boot shell's replacement by the app shell (a stable readiness marker,
  e.g. the nav landmark attached or the boot status element gone) before returning.
- `openNavIfCollapsed` retries the Menu toggle until the requested nav item is visible (bounded,
  e.g. 3 attempts) instead of a single click.
- No change to product code or to the mocked API routes.

## Acceptance Criteria

- [ ] Given a throttled bundle fetch (Playwright route delay of 3 s on the bundle), When the
      mobile and desktop projects run, Then every test that navigates passes.
- [ ] Given the live edge, When `ui-smoke` runs 3 times per host, Then no test fails on a nav
      click timeout.
- [ ] The tests that assert the boot shell itself (`mobile: the drawer opens and navigates while
  the app is still checking`, the deploy-gated boot tests) keep exercising the boot state.

## Out of Scope

- Edge/CDN performance tuning.
