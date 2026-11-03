## 2026-11-03 — chore(backend): rename the crate and binary to kinhive-backend

- Scope: `packages/backend/Cargo.toml` and `Cargo.lock` (package name), every `backend_rs` path in
  `packages/backend/src` and `packages/backend/tests`, the `RUST_LOG` default filter, the binary
  path in root `package.json` (`dev:backend`), `packages/backend/Dockerfile`, `scripts/hot-patch.sh`,
  `scripts/deploy-gate.sh`, `tests/e2e/test_backend_e2e.test.mts`,
  `tests/e2e/test_search_ui.spec.ts`, `README.md`, `README.pl.md`, `docs/07-testing-strategy.md`,
  `docs/10-deployment.md`, `packages/backend/README.md`, and the regenerated OpenAPI artifacts.
- Why lightweight: a pure identifier rename. No behavior, API shape, event, projection, schema or
  Cedar policy change; the generated OpenAPI differs only in its `info.title`, and the versioned
  wire/data identity surface is out of scope (tracked by #240).
- Risk check: the crate keeps its lib/bin split, so `kinhive-backend` builds the `kinhive_backend`
  lib and the `kinhive-backend` binary; `health-probe` and `export-openapi` bins are untouched.
  Containers started from an image published before the rename still run
  `/usr/local/bin/backend-rs`, so `hot-patch.sh` copies over the path the container's `CMD` names
  (falling back to probing both known paths) and `deploy-gate.sh` resolves the binary per container
  and per pinned image. `cargo build`, `fmt`, `clippy --tests -D warnings`, `pnpm test:backend` and
  `pnpm build:web` run on this branch.
- Follow-up: none in-repo; the remaining identity items are the wire/data surface (#240).
