# API Client Cache Dependency Policies

## Context
- Frontend moved to REST client and no longer uses tRPC.
- We need dependency-aware client behavior so mutations (for example, join share) update or invalidate related query results.
- OpenAPI can provide strong request/response typing, but side-effect relationships between calls are domain semantics.
- Goal: combine generated API types/client with explicit cache policies and optimistic update rules.

## Phase 1: Foundation (Generated Client + Cache Core)
- [ ] Add OpenAPI-based type generation script for web client from /api/openapi.json.
- [ ] Integrate generated types with current REST client adapter layer.
- [ ] Add cache/query core layer (TanStack Query Core) without React dependency.
- [ ] Define canonical query-key registry for all existing list/detail resources.
- [ ] Add shared cache utilities for invalidate, patch, rollback, and stale marking.

## Phase 2: Mutation Dependency Policies
- [ ] Define explicit policy map per mutation (createShare, joinShare, removeShare, ticket revoke, peer revoke).
- [ ] Implement joinShare policy: optimistic update listShares/joinedTickets + rollback path.
- [ ] Implement createShare policy: optimistic listShares insert + rollback path.
- [ ] Implement removeShare policy: optimistic listShares removal + rollback path.
- [ ] Add invalidation fan-out for related resources (activity, peers, share details, sync progress).

## Phase 3: Optional Automation Layer
- [ ] Add operation metadata format for dependency hints (code map and/or OpenAPI extensions).
- [ ] Add helper that resolves metadata hints into cache actions.
- [ ] Keep manual overrides for high-risk or cross-resource side effects.
- [ ] Document boundaries: what is auto-derived vs manually declared.

## Phase 4: Refactor + Hardening
- [ ] Extract API data contracts into a dedicated types module separate from request execution.
- [ ] Consolidate duplicate API tests into shared fetch-behavior test helpers.
- [ ] Add integration tests validating cache side effects of mutations, not only HTTP request shape.
- [ ] Verify UI call sites consume cache-aware APIs consistently (no ad hoc local invalidation logic).

## Acceptance Criteria
- [ ] Cache key strategy is centralized and documented.
- [ ] joinShare visibly updates shares/tickets without requiring full-page refresh.
- [ ] Optimistic updates have deterministic rollback on error.
- [ ] Mutation side-effect behavior is covered by unit/integration tests.
- [ ] OpenAPI generation is reproducible in scripts and CI.
- [ ] All legacy one-off invalidation logic is removed or intentionally retained with justification.
