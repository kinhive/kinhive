# User Story 104: ui-smoke waits for app readiness before clicking navigation

## Status

State: Implemented
Readiness: Test-only fix handed off as a PR (the PR is the handoff). TDD evidence: the race was
reproduced deterministically before the fix — under the slow-edge knobs (3 s bundle route delay +
2 s startup-probe delay) the pre-fix helpers failed 3 of 3 navigating tests on the mobile project
with the live signature (nav item click timing out at the 60 s test timeout against the boot
shell's disabled nav item); after the fix the whole suite passes on mobile and desktop in three
modes (3 s bundle delay: 45 passed, bundle + probe throttle: 45 passed, no throttle: 45 passed).
Gate green locally: prettier/eslint, web unit 229/229, web integration 28/28, `pnpm
test:e2e:quick` (14 passed). Live verification DONE (2026-10-31, deployed edge): `ui-smoke` 3
runs per host — 6 runs, zero nav-click-timeout failures (host-a: 45/45 twice plus one run with a
single non-nav failure; host-b: 45/45 three times). The one non-nav failure is the finding-10
layout assertion racing the render of a real 24-share list (measured 349 vs 369 px; reproduced 1
of 3 targeted re-runs on host-a, never in the local empty state) — a separate defect class, filed
as a follow-up card. All three acceptance criteria are met; close out to Done when PR #114 merges.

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
still present with the drawer closed. Measured mechanism: the boot shell's drawer-open state does
not survive its replacement by the app shell (`UISHELL-004` mounts exactly one screen at a time),
so a Menu toggle issued too early is lost and the nav item the test then clicks never appears.

## Design

- `expectAppReady` is the readiness gate: the Status landmark renders only in the app shell
  (`UISHELL-004`), so `openApp` and the new `reloadApp` helper wait for it (plus the title and the
  shared header) before any navigation runs. Every `page.reload(...)` in the suite goes through
  `reloadApp`, so tests that stub routes and reload cannot click while the boot shell is up.
- `openNavIfCollapsed(page, label)` retries the Menu toggle (bounded, 3 attempts) until the
  drawer is open AND the requested nav item is visible; the success signal is the item, not
  `aria-expanded` alone (the nav stays `visibility: visible` during its 200 ms slide-out, so an
  item-visibility-only signal fires against a closing drawer).
- Two env-gated slow-edge knobs reproduce the race on demand: `UI_BUNDLE_DELAY_MS` (Playwright
  route delay on `/dist/main.js`) and `UI_STARTUP_PROBE_DELAY_MS` (route delay on the
  `/api/nodeInfo` startup probe). A bundle delay alone is absorbed by `waitUntil:
"domcontentloaded"` (module scripts block it — measured: DCL lands ~3.1 s after a 3 s delay), so
  the observable race window is bundle execution -> app shell ready, which the probe throttle
  widens deterministically.
- No change to product code or to the mocked API routes.

## Acceptance Criteria

- [x] Given a throttled bundle fetch (Playwright route delay of 3 s on the bundle), When the
      mobile and desktop projects run, Then every test that navigates passes. (Measured
      2026-10-31: 45 passed / 11 project-skips with `UI_BUNDLE_DELAY_MS=3000`, and again with the
      stronger `UI_BUNDLE_DELAY_MS=3000 UI_STARTUP_PROBE_DELAY_MS=2000`.)
- [x] Given the live edge, When `ui-smoke` runs 3 times per host, Then no test fails on a nav
      click timeout. (Measured 2026-10-31 on the deployed edge: 3 runs per host — 6 runs, zero
      nav-click-timeout failures. host-a: 45/45 twice and one run with a single non-nav failure
      (the finding-10 layout assertion, filed as a follow-up); host-b: 45/45 three times.)
- [x] The tests that assert the boot shell itself (`mobile: the drawer opens and navigates while
the app is still checking`, the deploy-gated boot tests) keep exercising the boot state. (Both
      keep their own boot-state assertions and clicks untouched; green in all three verification
      modes.)

## Out of Scope

- Edge/CDN performance tuning.
