## 2026-11-02 — Install pnpm from npm in the web image (Node 26 ships no corepack)

- Scope: packages/web/Dockerfile
- Why lightweight: Node stopped bundling corepack in v25, so `RUN corepack enable` failed with `corepack: not found` (exit 127) and broke `Docker Build And Compose E2E` on main. Both stages now install pnpm from npm at the version `package.json#packageManager` pins, read inside the image so the pin stays single-sourced. Dockerfile-only, no application logic or behaviour change.
- Risk check: the version lookup was exercised on Node 26 — `npm install -g pnpm@10.33.0` succeeds and `pnpm --version` reports 10.33.0. The image build itself is covered by `Docker Build And Compose E2E`, which skips on pull_request, so the post-merge dispatch run is the end-to-end proof.
- Follow-up: none. When the pnpm pin moves to 12 (Story #238) the Dockerfile needs no edit; it follows `packageManager`.
