# Kinhive Monorepo

This repository contains two Node.js/TypeScript packages managed with pnpm workspaces and Turborepo:

- `@kinhive/tracker` – Bittorrent tracker server wrapper.
- `@kinhive/seeder` – WebTorrent-based seeder for providing content to the tracker.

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
Run from repo root (pnpm examples shown; `npx` still works for turbo if preferred):

```sh
# Build all packages
pnpm turbo run build

# Start tracker only (needs env)
TRACKER_PORT=8000 pnpm turbo run dev --filter=@kinhive/tracker

# Start seeder only (needs SEEDER_PEER_ID and optional TRACKER_ANNOUNCE)
SEEDER_PEER_ID=ABCDEFGHIJKLMNOPQRST TRACKER_ANNOUNCE=ws://[::1]:8000 pnpm turbo run dev --filter=@kinhive/seeder

# Start both (provide all env vars)
TRACKER_PORT=8000 SEEDER_PEER_ID=ABCDEFGHIJKLMNOPQRST pnpm turbo run dev --filter=@kinhive/tracker --filter=@kinhive/seeder

# Alternative filter syntax (pnpm built-in)
TRACKER_PORT=8000 pnpm -F @kinhive/tracker dev
SEEDER_PEER_ID=ABCDEFGHIJKLMNOPQRST pnpm -F @kinhive/seeder dev
```

You can also use the VS Code compound debug configuration `Tracker + Seeder`.

## Environment Variables
Root `.env.example` demonstrates variables:

- `TRACKER_PORT` – Port for tracker server (1–65535).
- `SEEDER_PEER_ID` – 20 ASCII characters identifying the seeder peer.
- `TRACKER_ANNOUNCE` – Comma-separated list of announce URLs (optional for seeder; tracker logs its own list).

The tracker will read `TRACKER_PORT`; the seeder reads `SEEDER_PEER_ID` and optionally `TRACKER_ANNOUNCE`.

## Seeder Sample Data
Sample files live in `packages/seeder/ToSeed`. Adjust or add paths via `seeder.addSeedPath()` logic in `packages/seeder/src/index.mts`.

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

## License
Private / Internal – no explicit license.
