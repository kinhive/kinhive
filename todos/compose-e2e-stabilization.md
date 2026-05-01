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

- [ ] Update `test_search_ui.compose.spec.ts` to handle the entitlement flow (ticket issuance now returns entitlements; join may require passing entitlementId)
- [ ] Verify compose spec passes locally with `docker compose up --build && pnpm test:e2e:compose`
- [ ] Ensure the compose spec handles the new `ShareJoinInput.entitlementId` optional field correctly

## Phase 3: CI hardening

- [ ] Add a CI matrix strategy or conditional to skip `compose-e2e-test` when Docker images haven't changed (optional performance improvement)
- [ ] Add compose test failure artifacts (screenshots, error contexts) to CI workflow upload
- [ ] Document the local dev workflow for running compose tests in `docs/07-testing-strategy.md`

## Acceptance Criteria

- [ ] `pnpm test:e2e:compose` passes locally against a running compose stack
- [ ] The `compose-e2e-test` CI job passes on master
- [ ] The regular `pnpm test:e2e` does NOT run compose specs
- [ ] Docs explain how to run compose tests locally
