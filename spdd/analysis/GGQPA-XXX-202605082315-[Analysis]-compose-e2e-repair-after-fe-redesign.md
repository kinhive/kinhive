# Analysis — Compose E2E Repair After FE Redesign

| Field  | Value                                                                                                               |
| ------ | ------------------------------------------------------------------------------------------------------------------- |
| ID     | GGQPA-XXX-202605082315-[Analysis]-compose-e2e-repair-after-fe-redesign                                              |
| Story  | Follow-up to `spdd/archive/User-story-3/requirements/[User-story-3]shared-folder-ui-flow-redesign-phase-2-and-3.md` |
| Status | Local E2E selector repair implemented                                                                               |
| Author | Sisyphus                                                                                                            |

---

## Question

How should we restore the compose/browser E2E suite after the frontend redesign without blocking the event-sourcing migration cleanup?

## Observations

- `tests/e2e/test_search_ui.compose.spec.ts` still drives older UI flows such as the Folders tab, share creation modal, generated link flow, and two-peer join/sync path.
- The frontend redesign story changed user-facing structure enough that these tests are likely asserting stale selectors or stale navigation assumptions.
- Local devcontainer verification is not equivalent to CI for compose E2E:
  - CI runs Playwright on the host and uses `COMPOSE_PEER1_URL=http://localhost:3000` plus `COMPOSE_PEER2_URL=http://localhost:3002`.
  - The devcontainer cannot reliably reach those host-published ports when local dev servers already occupy them.
  - Service DNS names like `peer-1-web` are also unavailable unless the devcontainer is attached to the compose network with Docker DNS configured for the browser process.
- The compose network had a separate infrastructure issue: a hard-coded `172.28.0.0/16` subnet can collide with existing local Docker networks. Removing fixed IPAM lets Docker allocate a free subnet.

## Scope

Repair only the compose/browser E2E suite and its test harness. Do not change production UI behavior solely to satisfy stale selectors.

In scope:

- Update `tests/e2e/test_search_ui.compose.spec.ts` to match the redesigned UI flow.
- Update `tests/e2e/test_search_ui.helpers.ts` if helper names or selectors no longer express the current interface.
- Prefer accessible selectors (`getByRole`, labels, visible names) that reflect current UX copy.
- Keep CI URLs on `localhost:3000` and `localhost:3002` unless CI evidence shows those ports are unavailable.
- Add a documented local override recipe for devcontainers if local compose verification requires alternate host ports.

Out of scope:

- Reverting frontend redesign work.
- Reintroducing old UI labels only for tests.
- Changing event-sourcing schema or backend persistence.
- Solving all devcontainer-to-compose networking limitations.

## Proposed Approach

1. Run the redesigned web app locally and record the current happy paths for:
   - Create folder/share on peer 1.
   - Generate ticket/link on peer 1.
   - Join from peer 2.
   - Sync a file from peer 1 to peer 2.
2. Rewrite compose E2E helpers around those current interactions.
3. Run the compose stack with CI-like URLs on a clean runner or a local host without port collisions.
4. Separately document devcontainer local verification, including alternate port overrides and any network attachment requirements.

## Acceptance Criteria

- `pnpm test:e2e:compose` passes in CI after Docker images are loaded and compose is started.
- The tests exercise the redesigned UI instead of hidden implementation details.
- Compose teardown still runs on failure and leaves no containers or volumes behind.
- Local troubleshooting notes explain how to run the same tests when `3000`, `3002`, `13000`, or `13002` are occupied.

## Risks

- UI copy may still be in flux after the redesign; use role/name selectors, but keep helpers small so updates are localized.
- Browser tests from inside a devcontainer may fail for networking reasons even when CI would pass; treat local devcontainer failures separately from CI host failures.
- File sync timing remains asynchronous; assertions should wait for user-visible sync completion or filesystem state rather than fixed sleeps.

## Implementation Note - 2026-05-09

The local `tests/e2e/test_search_ui.spec.ts` suite was repaired against the redesigned UI copy and structure:

- `tests/e2e/test_search_ui.helpers.ts` now waits for the current Folders empty state and opens the redesigned create/join modals by their visible button names.
- `tests/e2e/test_search_ui.spec.ts` now uses the current details modal close button, invite-link controls, peer-list copy, and a stable Folder ID extraction from the visible details card.
- Verification passed locally with `pnpm exec playwright test tests/e2e/test_search_ui.spec.ts --project=chromium`, `pnpm test:ci`, `pnpm lint`, `pnpm format:check`, and file diagnostics on the changed Playwright files.
