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

## Audit Notes (2026-04-09)

Current frontend API usage is already HTTP-based, but exposed through a `trpcClient` abstraction in `packages/web/src/client/api.ts`.

Verified frontend method-to-route mapping:
- `nodeInfo.query()` -> `GET /api/nodeInfo`
- `sharesList.query()` -> `GET /api/sharesList`
- `shareCreate.mutate()` -> `POST /api/shareCreate`
- `shareJoin.mutate()` -> `POST /api/shareJoin`
- `shareRemove.mutate()` -> `POST /api/shareRemove`
- `shareSyncProgress.query(shareId)` -> `GET /api/shareSyncProgress?shareId=...`
- `activityList.query()` -> `GET /api/activity`
- `issuedTickets.query()` -> `GET /api/tickets/issued`
- `joinedTickets.query()` -> `GET /api/tickets/joined`
- `ticketRevoke.mutate()` -> `POST /api/tickets/revoke`
- `peersList.query()` -> `GET /api/peers`
- `peerRevoke.mutate()` -> `POST /api/peers/revoke`
- `sharePeers.query(shareId)` -> `GET /api/sharePeers?shareId=...`

Verified backend route registrations are currently in `packages/backend/src/lib.rs` and include `GET /api/openapi.json` plus the legacy camelCase-style endpoints above.

Frontend migration progress started:
- Added REST client module: `packages/web/src/client/api-rest.ts`
- Migrated first hook to REST client: `packages/web/src/client/hooks/useShares.ripple`
- Added unit tests for REST client request behavior: `packages/web/src/client/api-rest.test.ts`

No-deprecation cutover decision:
- Frontend migrated directly to REST client without a parallel tRPC deprecation phase.
- Removed tRPC client implementation from `packages/web/src/client/api.ts`.
- Updated all remaining frontend call sites (`App.ripple`, `ShareDetails.ripple`, `mountCache.ts`) to use `apiRestClient`.
- Updated API unit tests to validate REST client behavior (`api.test.ts`, `api-rest.test.ts`).

Note: Backend already has OpenAPI integration via `utoipa` crate. See `/packages/backend/README.md` for schema registration details.

## Phase 1: Define OpenAPI Migration Plan

- [x] Audit existing tRPC endpoints and map them to REST HTTP methods/paths
- [ ] Document OpenAPI response schemas for all endpoints
- [x] Plan frontend changes: replace tRPC client with fetch-based REST client
- [x] Identify deprecation timeline: no parallel phase, direct cutover to REST client

## Phase 2: Migrate Frontend API Client

- [x] Create REST API client in `/packages/web/src/client/api-rest.ts`
- [x] Migrate `useShares.ripple` to use REST endpoints
- [x] Migrate all other hooks to use REST endpoints
- [x] Remove tRPC client initialization
- [x] Update API tests to verify REST endpoints

## Phase 3: Verify & Deprecate tRPC

- [ ] Run E2E tests with new REST client
- [ ] Verify all frontend functionality with REST endpoints
- [ ] Remove tRPC routes from backend if no longer needed
- [ ] Update `packages/backend/README.md` with REST API documentation

## Acceptance Criteria

- [x] All frontend API calls use REST endpoints (no tRPC calls remain)
- [ ] OpenAPI docs available at `GET /openapi.json`
- [ ] Swagger UI available at `/api/docs` (if desired)
- [ ] All E2E tests pass with REST-based client
- [ ] Frontend build completes without deprecation warnings
