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

# Peer Authentication (Ed25519)
# Private key for this peer (64 hex characters)
# Leave empty on first run to auto-generate - the console will log a new keypair
PEER_PRIVATE_KEY=

# Path to JSON file mapping trusted peer IDs to their public keys
# Format: {"<peer-id>": "<64-hex-pubkey>", ...}
# See trusted_peers.example.json for reference
TRUSTED_PEERS_JSON=./trusted_peers.json
```

- `SEEDER_FILES_DIRS` allows passing multiple directories and expects a Jellyfin-like structure:
  - `Movies/<MovieName>/**` – one torrent per movie (the `<MovieName>` folder)
  - `TV/<SeriesName>/**` – one torrent per series (the `<SeriesName>` folder, including seasons)
  - Otherwise: each first-level directory under a seed dir is treated as a separate torrent.

### Peer Authentication Setup

This tracker uses **mutual Ed25519 authentication** to restrict connections to trusted peers only:

1. **Generate Your Keypair**
   - On first run without `PEER_PRIVATE_KEY` set, the backend will generate a new Ed25519 keypair
   - The console will log: `Generated new Ed25519 keypair for peer authentication`
   - Copy the private key (64 hex characters) to `PEER_PRIVATE_KEY` in `.env.local`
   - Share your public key with other trusted peers via a secure channel

2. **Exchange Public Keys**
   - Each peer must manually exchange public keys with peers they want to trust
   - Use secure out-of-band communication (Signal, PGP email, in-person, etc.)
   - This establishes bidirectional trust - both peers must add each other

3. **Configure Trusted Peers**
   - Create a JSON file (e.g., `trusted_peers.json`) mapping peer IDs to public keys:
     ```json
     {
       "peer1Id12345678901": "abc123...",
       "peer2Id98765432109": "def456..."
     }
     ```
   - Set `TRUSTED_PEERS_JSON` to the path of this file (relative to backend package root)
   - See `packages/backend/trusted_peers.example.json` for reference format

4. **Authentication Protocol**
   - Uses BEP 10 (Extension Protocol) with custom `p2p_auth` extension
   - Challenge-response flow with Ed25519 signatures on random nonces
   - 5-second timeout - connections fail if authentication doesn't complete
   - Both sides verify the other's signature against trusted public keys
   - UDP tracker is disabled (only HTTP/WebSocket support authentication)

5. **Client Requirements**
   - Only custom BitTorrent clients supporting the `p2p_auth` extension can connect
   - Standard clients (qBittorrent, Transmission, etc.) will be rejected
   - All peers must be running compatible authentication code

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
