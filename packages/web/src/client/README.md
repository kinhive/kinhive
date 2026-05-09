# Web Client Module

This directory contains the frontend API client, data hooks, and UI components for Kinhive.

## Structure

- **`api-rest.ts`** — REST client implementation (fetch-based, type-safe)
- **`api-contracts.ts`** — Shared API input/output types
- **`api-data.ts`** — Data types for UI consumption (extends contracts)
- **`api.ts`** — Type exports (re-exports from contracts and data)
- **`types.ts`** — Ripple-specific types and reactive state interfaces
- **`hooks/`** — Ripple hooks for reactive data fetching and mutations
- **`components/`** — Ripple UI components (button, input, etc.)
- **`cache/`** — Client-side caching utilities for API responses
- **`utils/`** — Helper functions (formatting, validation, etc.)
- **`testUtils/`** — Test utilities for component and hook testing

## Working with the API Client

### Fetching Data

The REST client is used within Ripple hooks. Example:

```typescript
// useShares.ripple
import { apiRestClient } from '../api-rest.ts';

export function useShares() {
  let shares = $signal<Share[]>([]);

  async function loadShares() {
    shares = await apiRestClient.listShares();
  }

  return { shares: @shares, loadShares };
}
```

### Using Ripple Reactivity

**Important**: Always use `@` to access tracked values in templates and reactive reads:

```typescript
// ✅ Correct
export const App = () => {
  let query = $signal('');
  return <div>{@query}</div>;
};

// ❌ Wrong
export const App = () => {
  let query = $signal('');
  return <div>{query}</div>;  // Missing @ - won't be reactive
};
```

## Generated Types

- **`generated/`** — Auto-generated OpenAPI types from backend schema
- Run `pnpm generate:openapi` to regenerate after backend API changes
- Do not edit generated files directly; regenerate instead

## Testing

- **`api-rest.test.ts`** — Tests for REST client request handling
- **`api.test.ts`** — Type contract tests
- Run: `pnpm --filter @kinhive/web test:unit`

## Storybook Preview

- Run locally with `pnpm --filter @kinhive/web storybook`
- Build the static preview with `pnpm --filter @kinhive/web build-storybook`
- Story files live in `src/client/stories/` and mount real Ripple components with the shared `mountComponent` test helper
- Storybook uses the web Vite config plus the Ripple plugin; `.tsrx` stories stay as thin wrappers over real components so the preview stays aligned with the app runtime
- Theme switching is exposed through the Storybook toolbar, and viewport presets come from the `storybook/viewport` addon
- If Storybook/Vite and TSRX ever diverge, keep the fallback path as story wrappers that mount the real component instead of duplicating component logic

## Key Conventions

1. **Keep mutations in hooks**: API side effects belong in `.ripple` hook files
2. **Type all API calls**: Use strongly typed methods from `apiRestClient`
3. **Cache strategically**: Use `cache/` utilities for frequently fetched data (e.g., shares, peers)
4. **Respect @**: Reactivity requires `@` prefix in templates—linters enforce this
5. **Avoid direct fetch**: Always use `apiRestClient` instead of raw `fetch()` for consistency
