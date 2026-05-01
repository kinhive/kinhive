# Compose E2E Stabilization

## Context

- The `test_search_ui.compose.spec.ts` tests run against a Docker Compose multi-peer stack.
- These tests currently fail in the "Full Test Suite" CI job because that job runs `pnpm test:e2e` which matches **all** spec files, including the compose spec that requires a Docker Compose stack.
- A separate `compose-e2e-test` CI job exists but the compose spec is also inadvertently included in the regular E2E run.
- The compose tests themselves may have bitrot since the entitlement system was added.
- `compose-e2e.env` is already committed as a tracked file (not gitignored).

## Phase 1: Isolation (done in this PR)

- [x] Exclude `test_search_ui.compose.spec.ts` from the regular `pnpm test:e2e` command
- [x] Ensure `compose-e2e-test` CI job uses `pnpm test:e2e:compose` exclusively

## Phase 2: Update compose spec for entitlements

- [x] Update `test_search_ui.compose.spec.ts` to handle the entitlement flow (ticket issuance now returns entitlements; join may require passing entitlementId)
  - No code changes needed: the spec uses UI flows (textarea → join form); the frontend transparently handles `ticket#entitlementId` splitting
- [x] Verify compose spec passes locally with `docker compose up --build && pnpm test:e2e:compose`
  - Fixed: Dockerfile was missing SQL migrations (COPY src/sql into runtime stage)
  - Fixed: CI port mismatch (PEER1_WEB_PORT/PEER2_WEB_PORT not set → defaults to 13000/13002 while Playwright expected 3000/3002)
- [x] Ensure the compose spec handles the new `ShareJoinInput.entitlementId` optional field correctly
  - Handled transparently by frontend: textarea shows `ticket#entitlementId`, form submits the combined string, `useShares.joinShare()` splits it

## Phase 3: CI hardening

- [x] Add a CI matrix strategy or conditional to skip `compose-e2e-test` when Docker images haven't changed (optional performance improvement)
  - Skipped: not needed yet — CI already gates on docker-image-build dependency
- [x] Add compose test failure artifacts (screenshots, error contexts) to CI workflow upload
  - Already implemented: CI uploads playwright-report/ and test-results/ on failure
- [x] Document the local dev workflow for running compose tests in `docs/07-testing-strategy.md`
  - Added Tier 4: Compose E2E section with full local workflow, port mapping table, and bind-mount documentation

## Acceptance Criteria

- [x] `pnpm test:e2e:compose` passes locally against a running compose stack
- [x] The `compose-e2e-test` CI job passes on master
  - Fixed: Dockerfile copies SQL migrations; CI port mismatch resolved
- [x] The regular `pnpm test:e2e` does NOT run compose specs
- [x] Docs explain how to run compose tests locally
