# Kinhive Monorepo

This repository contains two Node.js/TypeScript packages managed with pnpm workspaces and Turborepo:

- `@kinhive/backend` – Iroh-based share/ticket API (tRPC).
- `@kinhive/web` – Web UI served via Vite + Ripple.

## Structure
```
packages/
  backend/
    src/
  web/
    src/
```

## Development Scripts
Run from repo root:

```sh
pnpm turbo run build               # Build all packages
pnpm -w run dev:backend            # Start backend only
pnpm -w run dev:web                # Start web only
pnpm -w run dev:all                # Start backend + web together

# Run two local peers (separate ports + separate Iroh data dirs)
pnpm -w run dev:peer1
pnpm -w run dev:peer2
```

You can also use the VS Code compound debug configuration `Backend + Web`.

## Environment Variables
Create `packages/backend/.env.local` with:

```env
BACKEND_STATS_PORT=46815

# Iroh persistent node data directory
# Use a different directory per peer when running multiple peers locally.
IROH_DATA_DIR=.data/iroh
```

## Notes
- The app currently supports creating shares and generating join tickets.
- A full multi-peer local harness is tracked in docs/todo.md.

## Adding New Packages
1. Create `packages/<name>` directory.
2. Add a `package.json` with scripts (`build`, `dev`, `lint`).
3. Add `tsconfig.json` extending `../../tsconfig.base.json`.
4. Update any shared README docs if needed.

## Linting & Formatting
Biome is configured at the root. Run:
```sh
pnpm turbo run lint
```

## Tailwind CSS Setup (Web)
- Tailwind v4 is configured via Vite’s `css.postcss` with `@tailwindcss/postcss` and `autoprefixer` in `packages/web/vite.config.ts`.
- Tailwind styles are loaded from `packages/web/src/client/tailwind.css` using `@tailwind base; @tailwind components; @tailwind utilities;`.
- Content scanning includes `.ripple` files via `packages/web/tailwind.config.ts`.

No standalone `postcss.config.*` is needed.

## License
Private / Internal – no explicit license.
