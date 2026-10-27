# Web Infrastructure Specification

Living specification for frontend infrastructure: server proxy, API client, utilities.

---

## Express Proxy Server

The web server serves static assets and proxies API requests to the backend.

### Static Assets

- Serves `index.html` at the root path (`/`).
- Serves static files from the `public/` directory.

### API Proxy

- Proxies all `/api/*` requests to the backend, including request body and HTTP method.
- Preserves upstream HTTP status codes and response body.
- Forwards the client's `Authorization` header verbatim; the proxy holds no credential of
  its own (see `specs/operator-auth.md` § "Trust Boundary").
- **WEBPROXY-001 (MUST).** `BACKEND_STATS_HOST` names a single backend host. When it carries
  a list (the backend's bind-list syntax), the proxy MUST use the first entry and MUST NOT
  interpolate the raw value into the target URL. An entry that is not a host name or IP
  literal MUST fail server startup with an actionable error; an unset or empty value falls
  back to `localhost`. An IPv6 literal MUST be bracketed in the target URL.
  Bound test: `packages/web/src/server.test.mts` § `parseBackendStatsHost`.
- **WEBPROXY-002 (MUST).** A deployment MUST prove the `/api` proxy path after every deploy:
  an unauthenticated `GET /api/nodeInfo` on the web port MUST answer `401` (proxy reaches the
  backend and the admin-token gate is on). `5xx`/connection errors mean the proxy is dead;
  `200` means the gate is off. Bound test: `infra/roles/kinhive/tasks/main.yml`
  "Verify the web /api proxy reaches the backend" + `docker-compose.prod.yml` web healthcheck.

### Unknown Routes

- Returns HTTP 404 for any route not matching static assets or the API proxy.

---

## REST API Client

The API client provides typed methods for communicating with the backend.

### Request Handling

- Sends `GET` requests for query/list endpoints.
- Sends `POST` requests with serialized JSON body for mutation endpoints.
- URL-encodes share IDs in path parameters (e.g., for sync progress queries).
- Attaches `Authorization: Bearer <token>` from the stored admin token when one is
  present (`specs/operator-auth.md` § "Token Verification").

### Error Handling

- Throws a descriptive error on non-2xx HTTP responses.
- On `401` the stored admin token is dropped and the app returns to the token gate
  (`specs/operator-auth.md` § "Admin Token").

### Response Validation

- **WEBCLIENT-001 (MUST).** Every API response body is validated against zod schemas
  generated from `packages/web/src/client/generated/openapi.json` before it reaches
  consumers. An ill-shaped response (missing required field, wrong type, `null` where the
  spec requires a value, unexpected enum value) MUST fail closed: the client throws
  `ApiValidationError` and no untyped payload may leak past the API client. Bound test:
  `packages/web/src/client/api-response-validation.test.mts` § `ill-shaped responses`.
  The generated validators' inferred types are proven identical to `openapi.d.ts` by a
  compile-time conformance assertion in
  `packages/web/src/client/api-response-conformance.mts`, and
  `pnpm check:openapi:generated` keeps `openapi.json`, `openapi.d.ts` and
  `openapi.zod.mts` in lockstep.
- **WEBCLIENT-002 (MUST).** A rejected response surfaces as `ApiValidationError` naming the
  endpoint, at most 10 zod issue paths, and a body excerpt bounded to 500 characters. A
  body that is not valid JSON (for example a proxy error page) yields the same error type
  instead of a parse crash. Bound test:
  `packages/web/src/client/api-response-validation.test.mts` § `validation error details`.

### Endpoint Coverage

- Share operations: `listShares`, `createShare`, `removeShare`, sync progress.
- Ticket operations: `listIssuedTickets`, `revokeTicket`.
- Peer operations: `listPeers`, `revokePeer`, share-scoped peers.
- System: `listMounts`, `listActivity`.

---

## Polling Utility

Background polling with visibility awareness.

### Timing

- Runs the poll function immediately on start, then at regular intervals.

### Error Backoff

- Backs off (increases interval) on consecutive errors.
- Resets interval to default after a successful poll.

### Visibility

- Pauses polling while the page/tab is hidden.
- Resumes immediately when the page becomes visible.

---

## Byte Formatter

Utility for human-readable byte size formatting.

- Formats `0` as "0 Bytes".
- Formats values under 1 KB as bytes.
- Formats KB, MB, and GB boundaries correctly.
- Rounds values to two decimal places.

---

## Mount Utilities

Utilities for resolving filesystem mount information.

### resolveMountForPath

- Finds an exact mount match for a given path.
- Finds the longest matching mount prefix when multiple mounts match.
- Returns `null` for paths not under any mount.
- Handles paths with and without trailing slashes.

### isPathReadOnly

- Detects read-only paths (based on mount type).
- Detects writable paths.
- Returns `false` for unmounted paths.

### getReadOnlyMountError

- Returns an error message when source path is read-only.
- Returns an error message when target path is read-only.
- Returns `null` for writable paths.
- Returns `null` for unmounted paths.

---

## Theme Toggle

Persists user theme preference to `localStorage`.

- Defaults to `light` when no stored value exists.
- Persists theme selection to `localStorage`.
- Reads and applies stored theme value on load.
- Rejects invalid stored values, falling back to default.

---

## Query Cache Utilities

Batch query cache patching with rollback support.

### patchMatchingQueriesData

- Updates all query entries whose key matches a given prefix.
- Rollback restores previous values for all patched queries.
- No-ops when no query keys match the prefix.
