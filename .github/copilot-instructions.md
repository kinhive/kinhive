# GitHub Copilot Instructions for Kinhive

## Project Setup

This is a monorepo using **pnpm** workspaces and Turbo.

### Package Manager
- **Always use `pnpm`**, never `npm` or `yarn`
- Install dependencies: `pnpm install`
- Run scripts: `pnpm <script-name>`

### Development Workflow

#### Running the Application
- **Always run the entire project**: `pnpm dev:all` (runs Rust backend + web)
- Backend only: `pnpm dev:backend`
- Web only: `pnpm dev:web`

#### Building
- Build all packages: `pnpm build`
- The web frontend must be built before running tests or viewing changes

#### Testing
- **Simple approach**: `pnpm test:e2e` - Playwright will automatically start test servers on separate ports (3001, 45816, 46816) and clean up afterward
- **Manual approach**: 
  1. Start dev servers on test ports: `WEB_PORT=3001 BACKEND_STATS_PORT=46816 IROH_DATA_DIR=.data/iroh-test pnpm dev:all`
  2. Run tests in separate terminal: `pnpm exec playwright test`
- Tests run on **separate ports** from development to avoid conflicts:
  - Dev: Web 3000, Backend 46815
  - Test: Web 3001, Backend 46816
- **Important**: `playwright.config.ts` has **no `webServer` block**. The test file (`test_search_ui.spec.ts`) spawns dev servers manually via `node:child_process` (`spawn`) and kills them in the `afterAll` cleanup hook.
  - Environment variables (`WEB_PORT`, `BACKEND_STATS_PORT`, `IROH_DATA_DIR`) are set directly in the spawn options for each child process.

## Technology Stack

### Frontend
- **Ripple**: Reactive UI framework
  - Documentation: https://ripple-lang.dev/
  - Tracked variables use `@` prefix for reactive access
  - Template syntax: Reactive expressions in JSX-like syntax
  - Example: `let count = track(0); <div>{@count}</div>`
- Vite for bundling
- Tailwind CSS v4
- tRPC client

### Backend
- Rust (`axum` + native Iroh crates)
- Iroh (`iroh`, `iroh-docs`, `iroh-blobs`, `iroh-gossip`) for ticket-gated private sharing

## Code Style

- Formatting: Biome (configured in `biome.json`)
- **Note**: `.ripple` files are not supported by Biome; format manually following TypeScript conventions
- TypeScript strict mode enabled

## Common Pitfalls

1. **Ripple Reactive Variables**: Always use `@` prefix when accessing tracked values in templates
   - ❌ `if (searchQuery)` 
   - ✅ `if (@searchQuery)`
   - ❌ `for (const item of items)`
   - ✅ `for (const item of @items)`

2. **Frontend Changes**: Must rebuild with `pnpm build` to see changes in production builds
   - The web `dev` script only runs the server, not Vite watch mode

3. **Port Conflicts**: 
   - Development:
     - Backend stats API: 46815
     - Web server: 3000
   - Testing (Playwright):
     - Backend stats API: 46816
     - Web server: 3001

4. **Background Processes**: Never wait for `pnpm dev` commands to finish - they run servers that won't terminate

## Environment Files

- Backend runtime env:
  ```
  BACKEND_STATS_PORT=46815
  IROH_DATA_DIR=.data/iroh
  kinhive_STRICT_AUTH=0
  ```
- Web: `packages/web/.env.local`
  ```
  WEB_PORT=3000
  BACKEND_STATS_PORT=46815
  ```

## Architecture

```
kinhive/
├── packages/
│   ├── backend/     # Rust Iroh backend (axum)
│   │   ├── src/
│   │   │   ├── lib.rs       # App wiring + handlers
│   │   │   ├── main.rs      # Binary entrypoint
│   │   │   ├── auth.rs      # EndpointHooks whitelist
│   │   │   └── watcher.rs   # Filesystem poll watcher
│   └── web/         # Frontend (Ripple) + Express proxy server
│       ├── src/
│       │   ├── client/      # Ripple frontend
│       │   └── server.mts   # Express server with tRPC proxy
│       └── public/          # Built assets served by Express
```

## Ripple Framework Notes

Ripple is a reactive framework where:
- `track(value)` creates reactive state
- `@variable` accesses the current value
- `@variable = newValue` updates the value
- `effect(() => { ... })` creates reactive effects
- Templates are JSX-like with reactive expressions

Always ensure proper `@` prefix usage in templates for reactivity to work correctly.
