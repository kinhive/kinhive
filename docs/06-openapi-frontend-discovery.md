# Frontend API Discovery via OpenAPI

## What is now available

The backend now exposes a machine-readable OpenAPI document at:

- `GET /api/openapi.json`

With the dev setup defaults, that is:

- `http://localhost:46815/api/openapi.json` (backend directly)
- `http://localhost:3000/api/openapi.json` (through web proxy)

## Why this helps frontend discovery

- The frontend can discover available endpoints, request payloads, and response shapes from one source of truth.
- API evolution becomes safer because generated types can be regenerated from backend docs.

## Recommended FE workflow

1. Run backend + web (`pnpm dev:all`).
2. Pull OpenAPI JSON from `/api/openapi.json`.
3. Generate TypeScript types/client from the spec.
4. Use generated types in frontend API layer.

## Suggested tooling options

- Types only: `openapi-typescript`
- Types + client generation: `orval`

## Example commands

Types only:

```bash
pnpm add -D openapi-typescript
pnpm exec openapi-typescript http://localhost:3000/api/openapi.json -o packages/web/src/client/generated/openapi.d.ts
```

Types + client:

```bash
pnpm add -D orval
# then configure orval.config.ts and generate
pnpm exec orval
```

## Backend implementation notes

OpenAPI is generated from Rust handlers/schemas using `utoipa` annotations in backend code.
