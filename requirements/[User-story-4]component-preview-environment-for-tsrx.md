# User Story 4: Component Preview Environment for TSRX

## Status

- State: Proposed
- Readiness: Not ready (decision gate)
- Priority: Medium

## Story

As a frontend developer,
I want an isolated component preview environment,
so that `.tsrx` UI components can be developed and reviewed quickly without full app flows.

## Decision Gate

Preferred direction: start with native Ripple Vite playground, then optionally adopt Storybook when TSRX React plugin maturity is sufficient.

## Acceptance Criteria

- [ ] Team chooses initial platform (native playground vs Storybook path).
- [ ] Developers can render core components with representative props.
- [ ] Preview environment has a documented run command and ownership.
- [ ] Migration path to richer tooling is captured.

## Delivery Phases

### Phase 1: Minimal Preview Runtime

- [ ] Create preview package and route table for component browsing.
- [ ] Render core components with mock data.
- [ ] Add `pnpm dev:playground` script.

### Phase 2: Interactive Controls

- [ ] Add prop controls for common input types.
- [ ] Add theme toggle and viewport presets.

### Phase 3: Optional Storybook Transition

- [ ] Re-evaluate `@tsrx/vite-plugin-react` maturity.
- [ ] Pilot Storybook integration if maturity/risk threshold is met.

## Blockers

- Tooling decision and owner assignment not finalized.

## Related Artifacts

- `packages/web/`
- `docs/spdd-workflow-reference.md`
