# User Story 4: Component Preview Environment for TSRX

## Status

- State: Done
- Readiness: Storybook preview runtime and toolbar controls available
- Priority: Medium

## Story

As a frontend developer,
I want an isolated component preview environment,
so that `.tsrx` UI components can be developed and reviewed quickly without full app flows.

## Decision Gate

Decision: adopt Storybook as the initial component preview environment.

Rationale: the project prefers the richer controls/documentation path now, accepting the TSRX/Storybook integration risk instead of starting with a custom native Ripple Vite playground.

## Acceptance Criteria

- [x] Team chooses initial platform: Storybook.
- [x] Developers can render core components with representative props.
- [x] Preview environment has a documented run command and ownership.
- [x] Migration path to richer tooling is captured.

## Delivery Phases

### Phase 1: Storybook Preview Runtime

- [x] Create Storybook configuration for `.tsrx` components.
- [x] Render core components with mock data.
- [x] Add documented Storybook run script.

### Phase 2: Interactive Controls

- [x] Add prop controls for common input types.
- [x] Add theme toggle and viewport presets.

### Phase 3: Hardening and Docs

- [x] Document TSRX/Storybook integration constraints and workarounds.
- [x] Capture migration path if Storybook proves incompatible with TSRX.

## Blockers

- Owner assignment not finalized.

## Related Artifacts

- `packages/web/`
- `packages/web/.storybook/`
- `packages/web/src/client/stories/`
- `packages/web/src/client/README.md`
- `docs/spdd-workflow-reference.md`
- `spdd/analysis/GGQPA-XXX-202605071100-[Analysis]-storybook-preview-decision.md`

## Implementation Notes

- Run locally with `pnpm --filter @kinhive/web storybook`.
- Verify a static preview build with `pnpm --filter @kinhive/web build-storybook`.
- Initial stories cover `ShareCard` and `SharePeerList` with representative props from existing component tests.
- Storybook loads the web Vite config, which already includes the Ripple plugin; the Storybook config guards Storybook transforms from re-processing `.tsrx` modules so Ripple remains the only `.tsrx` compiler in the preview pipeline.
- The preview toolbar now exposes a theme toggle and standard viewport presets for quick device checks.

## Archive

- archived: 2026-10-28
