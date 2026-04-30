# Unify Frontend Caching onto TanStack Query

## Context
- The frontend uses TanStack Query for most data (shares, tickets, peers, node info) but a separate hand-rolled stale-while-revalidate cache (`mountCache.ts`) for mounts.
- This creates inconsistent invalidation semantics, different stale-time behaviors, and two mental models for cache management.
- Mounts already have a query key defined in `queryKeys.ts` (`queryKeys.mounts()`), suggesting TanStack integration was intended.

## Phase 1: Migrate mount caching
- [ ] Replace `mountCache.ts` stale-while-revalidate with TanStack Query `fetchCached()` using `queryKeys.mounts()` and appropriate `staleTime` (currently 30s in mountCache, 15s in App.ripple polling)
- [ ] Update `App.ripple` mount polling to use the unified caching pattern (like shares)
- [ ] Update `CreateShareForm.ripple` and `JoinShareForm.ripple` to read mounts from TanStack cache
- [ ] Move `invalidateMountCache()` calls to use TanStack `invalidateQueries(queryKeys.mounts())`

## Phase 2: Cleanup
- [ ] Remove `mountCache.ts` entirely
- [ ] Remove `isPathReadOnly()` from `mountCache.ts` (should only exist in `mountUtils.ts`)
- [ ] Verify mount data flows through a single cache path

## Acceptance Criteria
- [ ] Single caching system (TanStack Query) for all API data
- [ ] Mount invalidation uses the same pattern as shares/tickets
- [ ] `mountCache.ts` deleted
- [ ] Frontend tests pass
- [ ] E2E tests pass (mount-dependent flows: create share, join share)
