# Collapse Frontend API Type Indirections

## Context
- The type flow has redundant hops: `openapi.d.ts` → `api-contracts.ts` → `api.ts` → `api-rest.ts` → `api-data.ts` → UI.
- `api.ts` is 100% passthrough re-exports from `api-contracts.ts` — zero filtering or transformation.
- `types.ts` defines `ShareItem` and `NodeInfo` as shadow duplicates of the OpenAPI-derived types.
- Consumers are inconsistent: some import from `api.ts`, `mutationPolicies.ts` imports from `api-contracts.ts` directly.
- `api-rest.ts` re-exports 8 input/output types that consumers could import directly.

## Phase 1: Remove barrel indirection
- [ ] Delete `api.ts` (pure passthrough barrel)
- [ ] Update all imports that reference `api.ts` to import from `api-contracts.ts` instead
- [ ] Remove re-exported input types from `api-rest.ts` (lines 40-49)
- [ ] Update consumers to import types directly from `api-contracts.ts`

## Phase 2: Unify shadow types
- [ ] Determine if `ShareItem` (in `types.ts`) and `Share` (in `api-contracts.ts`) can be unified
- [ ] If shapes match: make `ShareItem` an alias of `Share`, or eliminate it entirely
- [ ] Unify `NodeInfo` definitions similarly
- [ ] Update all component/hook imports

## Phase 3: Consistency cleanup
- [ ] Move `issueShareTicket` into `mutationPolicies.ts` pattern (currently does ad-hoc invalidation in `api-data.ts`)
- [ ] Remove `toQueryKey()` from `cacheUtils.ts` (no-op spread copy, used inconsistently)

## Acceptance Criteria
- [ ] 3-layer type flow: generated types → refined contracts → REST client → cached data → UI
- [ ] No duplicate type definitions for the same domain concept
- [ ] Consistent import source for all API types
- [ ] Frontend tests pass
