# Kinhive Monorepo

This repository contains two Node.js/TypeScript packages managed with pnpm workspaces and Turborepo:

- `@kinhive/backend` – Bittorrent tracker + stats API + seeder orchestration.
- `@kinhive/web` – Web UI served via Vite.

## Structure
```
packages/
  tracker/
    src/
  seeder/
    src/
    ToSeed/        # sample data being seeded
```

## Development Scripts
Run from repo root:

```sh
pnpm turbo run build               # Build all packages
pnpm -w run dev:backend            # Start backend only
pnpm -w run dev:web                # Start web only
pnpm -w run dev:all                # Start backend + web together
```

You can also use the VS Code compound debug configuration `Backend + Web`.

## Environment Variables
Create `packages/backend/.env.local` with:

```env
# Backend ports
TRACKER_PORT=45815
BACKEND_STATS_PORT=46815

# Seeder peer ID (exactly 20 ASCII chars)
SEEDER_PEER_ID=3156396365507262756743506841524e4b457657

# Seed directories (comma-separated list, required)
SEEDER_FILES_DIRS=packages/backend/ToSeed,../media/library
```

- `SEEDER_FILES_DIRS` allows passing multiple directories and expects a Jellyfin-like structure:
  - `Movies/<MovieName>/**` – one torrent per movie (the `<MovieName>` folder)
  - `TV/<SeriesName>/**` – one torrent per series (the `<SeriesName>` folder, including seasons)
  - Otherwise: each first-level directory under a seed dir is treated as a separate torrent.

## Seeder Sample Data & Directory
Sample files live in `packages/backend/ToSeed`. You can add subdirectories; each becomes a separate torrent in the UI.

Add more examples:
```zsh
mkdir -p packages/backend/ToSeed/Books && echo "Library index" > packages/backend/ToSeed/Books/index.txt
```

Restart required for the backend to rescan seed dirs at startup.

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
