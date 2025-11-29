# GitHub Copilot Instructions for Kinhive

## Project Setup

This is a monorepo using **pnpm** workspaces and Turbo.

### Package Manager
- **Always use `pnpm`**, never `npm` or `yarn`
- Install dependencies: `pnpm install`
- Run scripts: `pnpm <script-name>`

### Development Workflow

#### Running the Application
- **Always run the entire project**: `pnpm dev:all` (runs both backend and web)
- Backend only: `pnpm dev:backend`
- Web only: `pnpm dev:web`

#### Building
- Build all packages: `pnpm build`
- The web frontend must be built before running tests or viewing changes

#### Testing
- **Simple approach**: `pnpm test:e2e` - Playwright will automatically start test servers on separate ports (3001, 45816, 46816) and clean up afterward
- **Manual approach**: 
  1. Start dev servers on test ports: `WEB_PORT=3001 BACKEND_STATS_PORT=46816 TRACKER_PORT=45816 SEEDER_PEER_ID=1V9cePrbugCPhARNKEvW SEEDER_FILES_DIRS=ToSeed pnpm dev:all`
  2. Run tests in separate terminal: `pnpm exec playwright test`
- Tests run on **separate ports** from development to avoid conflicts:
  - Dev: Web 3000, Backend 46815, Tracker 45815
  - Test: Web 3001, Backend 46816, Tracker 45816
- **Important**: Playwright's webServer configuration in `playwright.config.ts` automatically starts and stops test servers
  - Uses `globalEnv` in `turbo.json` to pass environment variables through Turbo to child processes
  - Environment variables are passed directly in the webServer command to override `.env.local` defaults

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
- Node.js with TypeScript (using experimental transform types)
- tRPC server
- WebTorrent for BitTorrent tracker
- MiniSearch for full-text search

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
     - Backend tracker: 45815
     - Backend stats API: 46815
     - Web server: 3000
   - Testing (Playwright):
     - Backend tracker: 45816
     - Backend stats API: 46816
     - Web server: 3001

4. **Background Processes**: Never wait for `pnpm dev` commands to finish - they run servers that won't terminate

## Environment Files

- Backend: `packages/backend/.env.local`
  ```
  TRACKER_PORT=45815
  BACKEND_STATS_PORT=46815
  SEEDER_PEER_ID=<20-char-ascii>
  SEEDER_FILES_DIRS=ToSeed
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
│   ├── backend/     # BitTorrent tracker + tRPC API
│   │   ├── src/
│   │   │   ├── index.mts    # Main tracker server
│   │   │   ├── trpc.mts     # tRPC router
│   │   │   └── Seeder.mts   # WebTorrent seeder with search
│   │   └── ToSeed/          # Directories to seed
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
