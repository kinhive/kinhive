# Component-Level Frontend Tests

## Context
After decomposing `App.ripple` into separate tab/hook components (OverviewTab, TicketsTab, PeersTab, MountsTab, CommandPalette, ActivityStream), there are no component-level tests covering rendering or prop-passing correctness.

Current frontend tests cover only utility functions and API clients (`api.test.ts`, `formatters.test.ts`, `polling.test.ts`, `mountUtils.test.ts`, `cacheUtils.test.ts`, `mutationPolicies.test.ts`).

## Blockers
- Vitest config uses `environment: "node"` — no DOM available
- No Ripple vitest plugin exists for compiling `.ripple` files in tests
- `@testing-library` for Ripple doesn't exist (upstream uses `&[]` syntax, incompatible with this project's `@` syntax)

## Plan

### Phase 1: Extend utility/logic coverage (no infra change needed)
- [ ] Test `useShares` hook logic (create/join/remove error handling paths)
- [ ] Test `useTickets` hook logic (refresh, revoke flows)
- [ ] Test `usePeers` hook logic (revoke behavior)
- [ ] Test `useActivity` / `useNodeInfo` polling behavior
- [ ] Test `useMounts` hook (loading/error state transitions)

### Phase 2: Add component rendering tests (requires infra)
- [ ] Add `happy-dom` or `jsdom` vitest environment for component tests
- [ ] Investigate Ripple vitest plugin for `.ripple` file compilation
- [ ] If no plugin exists, test compiled output (`.ripple` → compiled JS) instead
- [ ] Write rendering tests for: MountsTab, OverviewTab, TicketsTab, PeersTab, CommandPalette
- [ ] Verify prop-passing correctness (especially tracked values with `@`)

### Phase 3: Integration between components
- [ ] Test tab navigation flow (activeTab state changes)
- [ ] Test modal open/close flows (CreateShareForm, JoinShareForm)
- [ ] Test CommandPalette keyboard shortcut handling

## Notes
- Phase 1 is actionable today — hook functions are plain TypeScript callable from vitest
- Phase 2 is blocked on Ripple tooling — may need to write a minimal vitest transform
- Until Phase 2, rely on E2E tests (`test_search_ui.spec.ts`) for component-level coverage
