# User Story 94: Mobile drawer nav unreachable while the app is still checking (live ui-smoke failures)

## Status

State: Defined
Readiness: Ready to take — reproduced on both live hosts 2026-10-28 (master@3064d55 deployed);
evidence is Playwright traces + page snapshots from the `ui-smoke` suite against
`https://host-a-30123.wykr.es` and `https://host-b-30124.wykr.es`.

## Story

As a phone-sized viewport user, I want the hamburger drawer to open reliably and take me to every
nav section, so that the app is fully navigable while the status line still says "Sprawdzanie…".

## Problem

The `ui-smoke` suite (mobile project, 390x844) fails deterministically on both hosts in the
"Known UX defects" group:

- `invite meta shows honest single-use state and status (finding 11)` and
  `locations list only directories and hide device paths behind details (finding 8)` time out
  after 30 s waiting for the nav items `Zaproszenia` / `Lokalizacje` (spec line `goToTab`).
- The failure snapshot shows the banner with the `☰ Menu` button still CLOSED and no drawer
  content in the accessibility tree at all, while the page body renders the Overview normally
  with the status line stuck at `Sprawdzanie… · Foldery: 1 · Oczekujące: 0`.
- Desktop flaked the same way once (finding 11 on host-a in the first run, green in the re-run),
  so the failure is a race, not a hard viewport constraint.
- The same suite runs green locally (Story 84 evidence: 36 passed, 8 project-skips), so the
  difference is the live environment: slower boot (auth probe → zod-validated API → polling) and
  the app sitting in the "checking" state while the test clicks `Menu`.

Suspected link: the endless expiry cascade (Story 93) keeps the status line in "Sprawdzanie…"
permanently on these hosts; if the drawer or its trigger is gated on the app settling, that loop
makes the race lose every time.

## Design

Open the drawer independent of load state (the trigger must never be swallowed by a busy overlay),
and make the nav source render all sections synchronously. If a section is deferred until data
arrives, show it disabled instead of absent.

## Acceptance Criteria

- [ ] Given a 390x844 viewport, When the app is still polling ("Sprawdzanie…"), Then clicking `Menu` opens the drawer with every nav item visible and clickable.
- [ ] Given the `ui-smoke` mobile project against a live host, When the suite runs, Then findings 8 and 11 reach their assertions instead of timing out in `goToTab`.
- [ ] Given the full `ui-smoke` suite against both live hosts, When it completes, Then the run is green apart from tests explicitly marked as known defects.
