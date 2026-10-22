# User Story 61: Clean Up pnpm Overrides When Upstream Ships Patched Versions

## Status

- State: Deferred
- Readiness: Specified and de-risked; execution waits on upstream direct dependencies publishing patched ranges. Re-check after `pnpm update` or when Dependabot bumps the relevant packages.

## Story

As a maintainer, I want a documented follow-up to remove the temporary `pnpm.overrides` added for security, so that the dependency tree tracks upstream versions natively once the direct dependencies ship patched releases.

## Problem

Commit `81818e8` (Dependabot remediation, 2026-10-22) added five `pnpm.overrides` in `package.json` to force patched versions of _transitive_ vulnerable dependencies (devalue, browserslist, ws, source-map-js, baseline-browser-mapping), because the direct dependencies had not yet published ranges that pull them in natively. Overrides are a blunt instrument: they mask upstream incompatibilities and can silently pin old versions long after they stop being necessary.

## Desired Outcome

Each override is removed as soon as the dependency tree resolves a patched version without it, verified by `pnpm audit` and the frontend test suite.

## Migration Plan

1. Pick one override (start with `devalue`, the one with the most open alerts).
2. Remove its line from `package.json` → `pnpm.overrides`.
3. `pnpm install`, then `pnpm audit` to confirm the vulnerable version no longer resolves.
4. `pnpm --filter @kinhive/web test:unit` and `pnpm build:web` to confirm no breakage.
5. If clean, keep the removal; otherwise restore the override and note why.
6. Repeat for the remaining overrides (browserslist, ws, source-map-js, baseline-browser-mapping).

## Verification

- `pnpm audit` shows zero findings for the removed override's package.
- `pnpm --filter @kinhive/web test:unit` passes (123+ tests).
- `pnpm build:web` green.

## Risks

- Removing an override too early lets an old transitive version resolve again if the direct dependency has not actually shipped the patched range — caught by `pnpm audit` in step 3.

## Out of Scope

- The remaining `braces` high (GHSA-vfj7-8cjw-p6xm, no patched release yet; tracked via Dependabot).
- Upgrading direct dependencies across majors (vite/storybook/vitest) — separate tier-2/3 SPDD work.

## Acceptance Criteria

- [ ] Each of the five overrides is removed once no longer needed, each in its own committed change with `pnpm audit` clean for that package.
