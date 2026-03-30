# Kinhive Monorepo

This repository contains a Rust backend and a web frontend managed from a pnpm + Turbo monorepo:

- `backend` – native Rust Iroh backend (`axum` + `iroh-docs` + `iroh-blobs` + `iroh-gossip`).
- `@kinhive/web` – web UI served via Vite + Ripple.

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
pnpm build                          # Build web + Rust backend
pnpm dev:backend                    # Start Rust backend only
pnpm dev:web                        # Start web only
pnpm dev:all                        # Start Rust backend + web together

# Run two local peers (separate ports + separate Iroh data dirs)
pnpm dev:peer1
pnpm dev:peer2
```

## Environment Variables
The backend reads env values from the process (and falls back to defaults):

```env
BACKEND_STATS_PORT=46815

# Iroh persistent node data directory
# Use a different directory per peer when running multiple peers locally.
IROH_DATA_DIR=.data/iroh

# Optional: enforce endpoint whitelist on managed ALPNs
kinhive_STRICT_AUTH=0
```

The web server reads:

```env
WEB_PORT=3000
BACKEND_STATS_PORT=46815
```

## Notes
- Share creation, ticket generation, and ticket join are implemented through the Rust backend API.
- `shareJoin` auto-whitelists ticket node IDs; `nodeInfo` exposes `whitelistedPeers`.
- Multi-peer local harness scripts are available (`dev:peer1`, `dev:peer2`).

## Control Plane vs Data Plane
- The HTTP API is intended as a control plane for the owner-facing frontend UI (create/list shares, generate/join tickets, node diagnostics).
- Peer-to-peer data synchronization and capability-bearing replication are handled by Iroh protocols (`iroh-docs`, `iroh-blobs`, `iroh-gossip`) over QUIC.
- Deployments may expose the HTTP API via reverse proxy if desired. When doing so, treat it as an admin/control endpoint and apply normal edge protections (TLS termination, authn/authz, rate limiting, network policy).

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
