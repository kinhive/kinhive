# tRPC to REST API Migration with OpenAPI

## Context

Currently, the frontend communicates with the backend using tRPC, which provides type safety through shared TypeScript types. However, a REST API with OpenAPI/Swagger documentation would provide several benefits:

- **Language-agnostic API**: Clients in any language can generate type-safe SDKs from OpenAPI specs
- **Better API documentation**: OpenAPI provides interactive API exploration through Swagger UI
- **Clearer separation of concerns**: REST endpoints are more explicit than RPC patterns
- **Industry standard**: REST + OpenAPI is the de facto standard for web APIs

Current endpoints using tRPC:
- `nodeInfo.query()` → `GET /api/nodeInfo`
- `sharesList.query()` → `GET /api/sharesList`
- `shareCreate.mutate()` → `POST /api/shareCreate`
- `shareJoin.mutate()` → `POST /api/shareJoin`
- `shareRemove.mutate()` → `POST /api/shareRemove`
- `issuedTickets.query()` → `GET /api/issuedTickets`
- `joinedTickets.query()` → `GET /api/joinedTickets`
- `ticketRevoke.mutate()` → `POST /api/ticketRevoke`
- `peersList.query()` → `GET /api/peersList`
- `activityList.query()` → `GET /api/activityList`

Note: Backend already has OpenAPI integration via `utoipa` crate. See `/packages/backend/README.md` for schema registration details.

## Phase 1: Define OpenAPI Migration Plan

- [ ] Audit existing tRPC endpoints and map them to REST HTTP methods/paths
- [ ] Document OpenAPI response schemas for all endpoints
- [ ] Plan frontend changes: replace tRPC client with fetch-based REST client
- [ ] Identify deprecation timeline: run both tRPC and REST in parallel until frontend migration complete

## Phase 2: Migrate Frontend API Client

- [ ] Create REST API client in `/packages/web/src/client/api-rest.ts`
- [ ] Migrate `useShares.ripple` to use REST endpoints
- [ ] Migrate all other hooks to use REST endpoints
- [ ] Remove tRPC client initialization
- [ ] Update API tests to verify REST endpoints

## Phase 3: Verify & Deprecate tRPC

- [ ] Run E2E tests with new REST client
- [ ] Verify all frontend functionality with REST endpoints
- [ ] Remove tRPC routes from backend if no longer needed
- [ ] Update `packages/backend/README.md` with REST API documentation

## Acceptance Criteria

- [ ] All frontend API calls use REST endpoints (no tRPC calls remain)
- [ ] OpenAPI docs available at `GET /openapi.json`
- [ ] Swagger UI available at `/api/docs` (if desired)
- [ ] All E2E tests pass with REST-based client
- [ ] Frontend build completes without deprecation warnings
