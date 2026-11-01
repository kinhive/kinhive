# Kinhive (kinhive)

## Stack

- Rust backend (axum + Iroh/SQLite/Cedar): `packages/backend`
- TypeScript web (Ripple/TSRX): `packages/web`
- pnpm monorepo orchestrated by turbo.

## Toolchain

- rust stable (see `rust-toolchain.toml`), pnpm 10.33 (see `package.json` `packageManager`).
- Node/pnpm/rust/uv are provisioned via mise in the dev environment.

## SPDD workflow (enforced by lefthook — never `--no-verify`)

Every non-merge commit needs whole-line trailers:
`SPDD: full|lightweight` and `Instructions-Read: <files you read>`.

- Full: new features / cross-module logic — stage `requirements/` + `spdd/analysis` + `spdd/prompt` in the same commit.
- Lightweight: bugfix/docs/deps — dated entry file in `spdd/review/waivers/`.
  Story numbers are allocated with `bash scripts/spdd-next-story.sh` (atomic ref
  reservation), never hand-picked as "max + 1".
  Canonical spec: `docs/spdd-workflow-reference.md` and `.github/copilot-instructions.md`.
- Diagrams are encouraged where they beat prose (flows, state machines, comparisons,
  measurements); the author decides. See `docs/spdd-workflow-reference.md` § Visuals.

## Commands

- dev: `pnpm dev:all` (or `pnpm dev:backend` / `pnpm dev:web`)
- build: `pnpm build` (web + `cargo build --release` backend)
- backend tests: `pnpm test:backend` (nextest) · fast: `pnpm test:backend:fast`
- frontend tests: `pnpm test:frontend` · quick e2e: `pnpm test:e2e:quick`
- CI gate: `pnpm test:ci`
- lint/format: `pnpm lint`, `pnpm format:check`

## Git

- Author: `baterja <nieinteresujsie@example.com>`.
- Never push to `master` — open a PR (`gh pr create`). Use stacked PRs when one change depends on another.
