# Web Infrastructure Specification

Living specification for frontend infrastructure: server proxy, API client, utilities.

---

## Express Proxy Server

The web server serves static assets and proxies API requests to the backend.

### Bind Address

- <!-- prettier-ignore -->
  **WEBHOST-001 (MUST).** `WEB_HOST` selects the address the server binds: unset → `127.0.0.1` (loopback only); set but empty → all interfaces (the explicit opt-in for direct-serving deployments); any other value → the literal address to bind (a host name or IP literal; an IPv6 literal may arrive bracketed and is unbracketed for `listen`). A value that is not a host name or IP literal MUST fail startup with an actionable error.
  Bound test: `packages/web/src/server.test.mts` § `parseWebHost` + § `web server bind default`. <!-- invariant: WEBHOST-001 -->

### Static Assets

- Serves `index.html` at the root path (`/`).
- Serves static files from the `public/` directory.

### API Proxy

- Proxies all `/api/*` requests to the backend, including request body and HTTP method.
- Preserves upstream HTTP status codes and response body.
- Forwards the client's `Authorization` header verbatim; the proxy holds no credential of its own (see `specs/operator-auth.md` § "Trust Boundary").
- <!-- prettier-ignore -->
  **WEBPROXY-001 (MUST).** `BACKEND_STATS_HOST` names a single backend host. When it carries a list (the backend's bind-list syntax), the proxy MUST use the first entry and MUST NOT interpolate the raw value into the target URL. An entry that is not a host name or IP literal MUST fail server startup with an actionable error; an unset or empty value falls back to `localhost`. An IPv6 literal MUST be bracketed in the target URL.
  Bound test: `packages/web/src/server.test.mts` § `parseBackendStatsHost`. <!-- invariant: WEBPROXY-001 -->
- **WEBPROXY-002 (MUST).** A deployment MUST prove the `/api` proxy path after every deploy: an unauthenticated `GET /api/nodeInfo` on the web port MUST answer `401` (proxy reaches the backend and the admin-token gate is on). `5xx`/connection errors mean the proxy is dead; `200` means the gate is off. Bound test: `infra/roles/kinhive/tasks/main.yml` "Verify the web /api proxy reaches the backend" + `docker-compose.prod.yml` web healthcheck; the probe's mechanics (upstream status passes through) are covered by `packages/web/src/server.test.mts` § `passes through upstream status and body`. <!-- invariant: WEBPROXY-002 -->
- **WEBPROXY-003 (MUST).** Non-`GET`/`HEAD` `/api/*` request bodies are buffered as raw bytes (never UTF-8-decoded) up to `MAX_PROXY_BODY_BYTES` (2 MiB, matching axum's default JSON limit) while stripping hop-by-hop request headers (`content-length`, `transfer-encoding`, `connection`, `host`, etc.) so non-UTF-8 bytes never corrupt `Content-Length` framing. A request body exceeding `MAX_PROXY_BODY_BYTES` MUST be rejected with HTTP `413` `{"error":"payload too large"}` before buffering unbounded bytes in memory. Bound tests: `packages/web/src/server.test.mts` § `preserves arbitrary non-UTF-8 bytes in proxied request bodies` <!-- invariant: WEBPROXY-003 -->
  - § `rejects oversized /api request bodies with 413 Payload Too Large`.

- <!-- prettier-ignore -->
  **WEBPROXY-004 (MUST).** When the upstream backend is unreachable or the proxy fetch throws before response headers are sent, the server logs the diagnostic server-side and answers HTTP `502` with `{"error":"bad gateway"}` — never exposing internal upstream hostnames, ports or raw error objects in the client response body. If the upstream stream fails after response headers have already been committed (`res.headersSent`), the proxy MUST destroy the downstream response socket (`res.destroy()`) rather than calling `res.writeHead(502, ...)` (which would throw an unhandled `ERR_HTTP_HEADERS_SENT` rejection and leave the downstream client socket hanging).
  Bound tests: `packages/web/src/server.test.mts` § `returns generic 502 JSON without leaking upstream host/port when backend is unreachable` + § `destroys downstream response without unhandledRejection when upstream aborts mid-stream`. <!-- invariant: WEBPROXY-004 -->

### Unknown Routes

- Returns HTTP 404 for any route not matching static assets or the API proxy.

### Trust Boundary TB-WEB-PATH

This trust boundary maps web request paths → static files.

**WEBPATH-001 (MUST).** A decoded request path is served only when it resolves inside the `public/` directory after canonicalization (realpath containment); every other path — undecodable, NUL-bearing, escaping via `..` or via a symlink out of `public/` — answers 404 per "Unknown Routes" above. Enforcing test module: `packages/web/src/server.test.mts`. <!-- invariant: WEBPATH-001 -->

---

## REST API Client

The API client provides typed methods for communicating with the backend.

### Request Handling

- Sends `GET` requests for query/list endpoints.
- Sends `POST` requests with serialized JSON body for mutation endpoints.
- URL-encodes share IDs in path parameters (e.g., for sync progress queries).
- Attaches `Authorization: Bearer <token>` from the stored admin token when one is present (`specs/operator-auth.md` § "Token Verification").

### Error Handling

- Throws a descriptive error on non-2xx HTTP responses.
- On `401` with the stored admin token attached as the Bearer credential, the token is dropped and the app returns to the token gate (`specs/operator-auth.md` § "Admin Token"); a `401` on a request without that credential only throws (see § "Probe-First Auth Gate", WEBGATE-002).

### Response Validation

- **WEBCLIENT-001 (MUST).** Every API response body is validated against zod schemas generated from `packages/web/src/client/generated/openapi.json` before it reaches consumers. An ill-shaped response (missing required field, wrong type, `null` where the spec requires a value, unexpected enum value) MUST fail closed: the client throws `ApiValidationError` and no untyped payload may leak past the API client. Bound test: `packages/web/src/client/api-response-validation.test.mts` § `ill-shaped responses`. The generated validators' inferred types are proven identical to `openapi.d.ts` by a compile-time conformance assertion in `packages/web/src/client/api-response-conformance.mts`, and `pnpm check:openapi:generated` keeps `openapi.json`, `openapi.d.ts` and `openapi.zod.mts` in lockstep. <!-- invariant: WEBCLIENT-001 -->
- **WEBCLIENT-002 (MUST).** A rejected response surfaces as `ApiValidationError` naming the endpoint, at most 10 zod issue paths, and a body excerpt bounded to 500 characters. A body that is not valid JSON (for example a proxy error page) yields the same error type instead of a parse crash. Bound test: `packages/web/src/client/api-response-validation.test.mts` § `validation error details`. <!-- invariant: WEBCLIENT-002 -->

### Endpoint Coverage

- Share operations: `listShares`, `createShare`, `removeShare`, sync progress.
- Ticket operations: `listIssuedTickets`, `revokeTicket`.
- Peer operations: `listPeers`, `revokePeer`, share-scoped peers.
- System: `listMounts`, `listActivity`.

---

## Probe-First Auth Gate

Startup screen selection between the admin-token gate and proxy-delegated auth (`specs/operator-auth.md` § "Admin Token").

- <!-- prettier-ignore -->
  **WEBGATE-001 (MUST).** With no stored admin token, the app probes `GET /api/nodeInfo` with no `Authorization` header of its own before enforcing the gate: `200` → delegated auth (an upstream proxy authenticated the request) → the app boots without the gate and attaches no `Authorization` header; `401` → the admin-token gate enforces → the gate boots; any other answer (including a network error) → the gate boots. A stored token boots the app immediately without probing.
  Bound test: `packages/web/src/client/utils/__tests__/authProbe.test.mts`. <!-- invariant: WEBGATE-001 -->

- <!-- prettier-ignore -->
  **WEBGATE-002 (MUST).** A `401` returns the app to the token gate only when the rejected request carried the stored admin token as its Bearer credential: the token is dropped and the app reloads. A `401` on a request that carried no Bearer credential MUST NOT reload — the reload would boot into the same `401` and loop behind a proxy that answers `401` itself.
  Bound tests: `packages/web/src/client/utils/__tests__/adminToken.test.mts`, `packages/web/src/client/api-rest.test.mts`. <!-- invariant: WEBGATE-002 -->

- <!-- prettier-ignore -->
  **WEBGATE-003 (MUST).** The gate unlocks on `Enter` in the token field as well as through its button, and a rejected token never returns to the gate silently: the `401` path flags the rejection in `sessionStorage` before reloading, and the gate renders a one-shot rejection notice from that flag (consumed on that render, so a later clean boot shows nothing).
  Bound tests: `packages/web/src/client/components/__tests__/AdminTokenGate.test.mts`, `packages/web/src/client/utils/__tests__/adminToken.test.mts`. <!-- invariant: WEBGATE-003 -->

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

- Formats `0`, negative and non-finite input as "0 B".
- Formats values under 1 KiB as bytes.
- Formats KiB, MiB, and GiB boundaries correctly, clamping larger values to PiB.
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

### isDirectoryMount

- Reads the `isDirectory` flag the mounts API reports for each entry.
- A directory whose name contains a dot is still a directory; a file bind mount is not.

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
