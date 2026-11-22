# Kinhive

## Stack

- Rust backend (axum + Iroh/SQLite/Cedar): `packages/backend`
- TypeScript web (Ripple/TSRX): `packages/web`
- pnpm monorepo orchestrated by turbo.

## Toolchain

- rust stable (see `rust-toolchain.toml`), pnpm 12.16.1 (see `package.json` `packageManager`).
- Node/pnpm/rust/uv are provisioned via mise in the dev environment.

## SPDD workflow (enforced by lefthook — never `--no-verify`)

<!-- prettier-ignore -->
Story cards are GitHub issues: label `type:story` plus exactly one `state:*` label. The issue number IS the story number, and the Projects v2 board is the backlog view. A new card starts as an issue, not as a file. A card that cannot proceed without baterja's pick carries `needs:decision` and a `## Open questions` section (options + recommendation) — never a buried `Readiness:` line.
Filter: `gh issue list --label needs:decision --state open`.
`state:in-progress` is a lease: the queue drainer sets it when it creates the card and releases it when no card and no open PR claim the issue any more (48 h for a hand-set claim). Never leave it on a story you stopped working on.

Every non-merge commit needs whole-line trailers: `SPDD: full|lightweight` and `Instructions-Read: <files you read>`.

- Full: new features / cross-module logic — stage `spdd/analysis` + `spdd/prompt` and reference the card with `Story: #<issue>` in the commit message.
- Lightweight: bugfix/docs/deps — dated entry file in `spdd/review/waivers/`.
- <!-- prettier-ignore -->
  A commit touching `packages/*/src/`, `packages/backend/tests/` or `tests/e2e/` is rejected unless it carries a `Story: #<issue>` line, stages analysis/Canvas artifacts, or stages a lightweight waiver entry.
  Canonical spec: `docs/spdd-workflow-reference.md` and `.github/copilot-instructions.md`.
- Diagrams are encouraged where they beat prose (flows, state machines, comparisons, measurements); the author decides. See `docs/spdd-workflow-reference.md` § Visuals.
- Markdown: a line break that carries meaning gets structure, not `<!-- prettier-ignore -->` — bound tests are nested `- Bound test:` bullets, `Date:`/`State:`/`Story:` headers are real bullets under `## Status` (the GH-406 pattern). The comment is for frozen `spdd/` artifacts only. See `docs/spdd-workflow-reference.md` § "Living Spec Conventions".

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
