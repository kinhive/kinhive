# User Story 110: Deterministic Activity-Card Layout Assertion in ui-smoke (Finding 10)

## Status

State: Implemented
Readiness: Test-only fix shipped on this branch (stacked on PR #114); the assertion now measures a settled layout from one atomic read. Live edge verified 3 consecutive runs per host on the deployed two-host edge with real state; local suite green including `UI_BUNDLE_DELAY_MS=3000`. Closes to Done when the PR merges.

## Story

As the maintainer, I want the ui-smoke finding-10 mobile layout assertion to be deterministic against a host carrying real state, so that a green or red run reflects the UI layout instead of when the shares list happened to finish rendering.

## Problem

`packages/web/e2e/ui-smoke.spec.mts` § `mobile: activity is a card at the end of Overview only (finding 10)` compared raw bounding boxes from two separate `boundingBox()` reads: the ActivityCard's `y` first, then the device `<details>` bottom. The Overview's data-backed sections (status line, folder preview, device panel) grow while the queries settle, so a render landing between the two reads shifts the device section down and the assertion compares positions from two different layouts. Measured on the deployed edge with real state (24 shares): `Received: 349` vs `Expected: >= 369`, reproducing intermittently (1 of 6 full-suite live runs, 1 of 3 targeted re-runs) and never in the local empty state where nothing grows mid-measure.

## Desired Outcome

The assertion measures a settled layout and both rects from the same layout instant, so the run outcome depends only on where the activity card actually sits.

## Design

1. Sample both rects in a single `page.evaluate` (one synchronous task, one forced layout): ActivityCard `y`, device `<details>` bottom, plus two structural checks — the device section precedes the card in DOM order and the card closes the Overview column.
2. Measure only the settled layout: poll until two consecutive samples 300 ms apart are identical (the data-backed sections stopped growing), bounded by a timeout.
3. Keep the tab-switch half of the scenario unchanged (the card must disappear outside Overview).

## Verification

- RED measured on the deployed edge (host-a, real state) with the pre-fix assertion: `expect(received).toBeGreaterThanOrEqual(expected) / Expected: >= 369 / Received: 349` — the exact live signature this card was filed for.
- GREEN on the deployed edge: the fixed test passes 3 consecutive runs per host (real state on both hosts).
- Local suite green including `UI_BUNDLE_DELAY_MS=3000`.
- Gate green: prettier/eslint, web unit, web integration, `pnpm test:e2e:quick`.

## Risks

- A layout that never settles fails the poll with "Overview layout settled" instead of a geometry message. That is intentional: a non-settling Overview is itself a defect the test should surface.

## Out of Scope

- The desktop finding-10 variant (`desktop: activity is a right rail beside capped-width content`): its assertion is horizontal (capped width, rail beside content), not driven by the vertical data settle that raced here.
- Product code — this story changes only the test.

## Acceptance Criteria

- [x] The failing assertion is reproduced on the live edge before the fix (red measured: `Received: 349` vs `Expected: >= 369`).
- [x] The assertion reads both rects atomically and measures the settled layout (two identical consecutive samples), with the activity card's DOM order asserted structurally.
- [x] The fixed test passes 3 consecutive runs per host against the deployed edge with real state.
- [x] The local suite stays green including `UI_BUNDLE_DELAY_MS=3000`, and the gate is green (prettier/eslint, web unit, web integration, `pnpm test:e2e:quick`).
