# User Story 59: Node Runtime Upgrade to Node 26

## Status

- State: Implemented
- Readiness: Toolchain upgraded to Node 26 in one PR (branch `chore/node26-toolchain`); upstream blockers cleared 2026-10-29 (`@tsconfig/node26` 26.0.1, `@types/node` 26.6.6, Node 26 Active LTS v26.13.0, `typescript-node:26-bookworm` tag published). Verified locally on Node v26.12.1: `pnpm install --frozen-lockfile`, `pnpm build`, web unit + integration, full backend suite (458 tests), `pnpm test:e2e:quick` (14 tests), `pnpm lint`, `pnpm format:check`, `pnpm dev:backend` smoke (API boots, admin-token gate 401/200), pre-commit hooks on the real commit. Open at merge time: CI run on the PR (Actions minutes exhausted — the local gate was run instead) and a devcontainer rebuild smoke (no Docker daemon in the verification container; the `26-bookworm` tag is confirmed published via the MCR registry API).
- Priority: Low (current Node 24 is LTS through April 2027 — no security urgency).
- Related stories:
  - User Story 2 — Dependency Upgrade Program and Verification (the meta-process for runtime upgrades).
  - User Story 15 — Documentation Directory Restructuring (cross-references will need a sweep).

## Story

As a maintainer of kinhive,
I want the entire toolchain pinned to Node 26 in one coordinated change,
so that we ride the current LTS line, pick up V8 + libuv improvements, and avoid the drift that happens when `.nvmrc`, the devcontainer image, `@tsconfig/node*`, and `@types/node` move at different cadences.

## Problem

Node 24 references are scattered across the repo and have to move atomically. The current pins are:

| Location                     | Current                                                       | File                       |
| ---------------------------- | ------------------------------------------------------------- | -------------------------- |
| `.nvmrc`                     | `24`                                                          | `.nvmrc`                   |
| `@tsconfig/node24` (devDep)  | `^24.0.4`                                                     | `package.json`             |
| `tsconfig.base.json` extends | `@tsconfig/node24/tsconfig.json`                              | `tsconfig.base.json`       |
| Devcontainer base image      | `mcr.microsoft.com/devcontainers/typescript-node:24-bookworm` | `.devcontainer/Dockerfile` |
| `@types/node` (devDep)       | `^24.12.3`                                                    | `package.json`             |

Skipping `@types/node@25` to land on `@types/node@26` (when published) keeps us on the same major as the runtime instead of a transitional state where typings are one major ahead of the runtime.

Bumping any one of these in isolation produces a configuration where TypeScript thinks we're targeting a different runtime than the container or `.nvmrc` declare. The bump must be one PR.

## Desired Outcome

- All five pin sites listed above reference Node 26.
- `@tsconfig/node26` is in `devDependencies` and `tsconfig.base.json` extends it.
- `@types/node` is on the `^26.x` line.
- Devcontainer rebuilds clean and produces a working dev environment (`pnpm install`, `pnpm build`, `pnpm test:frontend:unit`, `pnpm dev:backend` all green).
- CI passes on the upgrade branch (the workflow reads Node version from `.nvmrc` via `actions/setup-node` `node-version-file: ".nvmrc"` — no workflow change needed).
- No regressions in the SPDD pre-commit hooks that depend on `web-tree-sitter` runtime resolution (they currently work on Node 24 and the AST script doesn't use Node 25/26-specific APIs).

## Pre-conditions / Blockers

This story is **blocked** until all of the following are true. Verify before unblocking:

1. **`@tsconfig/node26` is published on npm.** Currently not published as of this story's authoring (October 2026 LTS promotion will likely trigger publication, similar to how `@tsconfig/node24` became available shortly after Node 24 LTS).
   - Verify: `curl -s https://registry.npmjs.org/@tsconfig/node26 | jq -r '."dist-tags".latest'` returns a version, not 404 / null.
2. **`@types/node@26` is published on npm.** Currently latest is `25.9.1`.
   - Verify: `curl -s https://registry.npmjs.org/@types/node | jq -r '."dist-tags".latest'` starts with `26.`.
3. **Node 26 reaches Active LTS** (scheduled October 2026 per Node's release calendar).
   - Verify: https://nodejs.org/en/about/previous-releases shows Node 26 in the "Active LTS" row.
4. **The `mcr.microsoft.com/devcontainers/typescript-node:26-bookworm` image exists.**
   - Verify: `docker manifest inspect mcr.microsoft.com/devcontainers/typescript-node:26-bookworm` succeeds.

If any of these are still pending when this story comes up for work, defer it and revisit on the next dependency-sweep cadence.

## Migration Plan

Execute as a single PR. Order matters because TypeScript needs the new tsconfig package to resolve before lint/build runs.

1. `package.json`
   - Replace `"@tsconfig/node24": "^24.0.4"` → `"@tsconfig/node26": "^26.0.0"` (use exact min-major published).
   - Replace `"@types/node": "^24.12.3"` → `"@types/node": "^26.0.0"` (or whatever the current `26.x` is at PR time).
2. `tsconfig.base.json`
   - Change `"extends": "@tsconfig/node24/tsconfig.json"` → `"@tsconfig/node26/tsconfig.json"`.
3. `.nvmrc` — change `24` → `26`.
4. `.devcontainer/Dockerfile` — change `FROM mcr.microsoft.com/devcontainers/typescript-node:24-bookworm` → `:26-bookworm`. Rebuild the devcontainer.
5. `pnpm install` to refresh `pnpm-lock.yaml`.
6. Node invocations — `--experimental-transform-types` does not exist in Node 26 (`node: bad option`); type-stripping for `.ts`/`.mts` is enabled by default since Node 23.6, and `erasableSyntaxOnly` in `tsconfig.base.json` makes the transform unnecessary. Drop the flag from the `packages/web` dev script, the e2e server spawn (`tests/e2e/test_search_ui.spec.ts`), and the `.vscode/settings.json` task regex. The production `CMD` (`packages/web/Dockerfile`) and `docker-compose.prod.yml` already run `node src/server.mts` without the flag.
7. Sweep of remaining Node 24 pin sites: `docker-compose.yml` `NODE_VERSION` build arg (both peers), `packages/web/Dockerfile` `ARG NODE_VERSION` default (builder + runtime stages), the `README.md`/`README.pl.md` prerequisites line, and the `.devcontainer/README.md` prebake example. Sync the Playwright pin in `.devcontainer/Dockerfile` to `1.64.1` to match `@playwright/test@^1.64.1` (risk item 4).

## Verification

- [x] `pnpm install --frozen-lockfile` succeeds on a fresh checkout.
- [ ] `node --version` inside the rebuilt devcontainer prints `v26.x.x`. — pending: no Docker daemon in the verification container; the `26-bookworm` tag is confirmed published (MCR registry tag list) and the rebuild smoke must run at the next devcontainer create.
- [x] `pnpm build` (web + backend) passes.
- [x] `pnpm lint` and `pnpm format:check` pass with no new errors.
- [x] `pnpm test:frontend:unit` and `pnpm test:frontend:integration` pass.
- [x] `pnpm test:backend` passes (Node version doesn't affect Rust build, but the test orchestration is npm-driven).
- [x] `pnpm test:e2e:quick` passes — Playwright must work against the new Node. (14/14 on Node v26.12.1.)
- [x] Pre-commit hooks (`scripts/hooks/advisory-spdd-lint-ast.mjs` in particular, which uses `web-tree-sitter` via dynamic `import()`) still execute on a real commit.
- [ ] CI green on the PR branch. — pending: GitHub Actions minutes are exhausted; the local CI-equivalent gate stands in (results above).

## Risks

- **`@types/node@26` API surface changes.** Node 25 and 26 will likely deprecate or remove some experimental APIs that `@types/node@24` still exposed. Type errors in TypeScript code that relied on those would be new build failures. Mitigation: skim the typescript-eslint output during verification; most fixes are import-rewrites or removed deprecated overloads.
- **Devcontainer rebuild flushes `node_modules` volume.** The repo uses a named docker volume `kinhive-node-modules` for `node_modules` (per `.devcontainer/devcontainer.json`). The rebuild will keep the volume but `pnpm install` will rewrite it for the new Node ABI. First post-upgrade install may take longer than usual.
- **Native module rebuilds.** `tree-sitter-rust` and `tree-sitter-typescript` are native bindings (`requiresBuild: true` in the pnpm store metadata). They get prebuilt binaries via tree-sitter's release artifacts; a Node-major bump can invalidate the prebuilt cache. Mitigation: `pnpm rebuild` after the version change; treat as part of expected verification.
- **Playwright Chromium ABI compatibility.** The Dockerfile bakes Playwright system deps via `npx -y playwright@1.59.1 install-deps chromium`. Node 26 is highly unlikely to break this, but the Dockerfile pins `playwright@1.59.1` separately from `@playwright/test` in `package.json`. Both should be bumped to the latest matching version when this story lands (currently kept in sync per the comment at `.devcontainer/Dockerfile:14`).

## Out of Scope

- Bumping the Rust toolchain (`rust-toolchain` is set by the devcontainer `rust:1` feature; orthogonal to Node).
- Switching package manager (pnpm version is read from `packageManager` in `package.json`; not affected by Node version).
- Workflow YAML changes — `actions/setup-node@v6` reads `.nvmrc` automatically.

## Acceptance Criteria

- [x] All five Node 24 pin sites listed in **Problem** now reference Node 26.
- [x] `@tsconfig/node24` is removed from `package.json`; `@tsconfig/node26` is the only `@tsconfig/node*` entry.
- [x] `@types/node` is on `^26.x`.
- [ ] CI passes on the PR. — pending: Actions minutes exhausted; local gate green (see **Verification**).
- [ ] Devcontainer rebuilds and produces a working environment with `node --version` printing `v26.x.x`. — pending: needs a Docker daemon; not verifiable from the build container.
- [x] No new SPDD waivers are introduced by this PR (the changes are mechanical and don't alter behavior).

## Reconciliation (2026-10-29)

Two items outside the original five pin sites surfaced during implementation and were folded into the Migration Plan as steps 6–7: the `--experimental-transform-types` invocations (a hard blocker — the flag does not exist in Node 26, so `pnpm dev:web` and the e2e spawn would fail on the new pin), and the additional Node 24 pins found by the sweep (`docker-compose.yml` build arg, `packages/web/Dockerfile` `ARG` defaults, the README prerequisites lines, the `.devcontainer/README.md` example). Risk item 4 was executed: the `.devcontainer/Dockerfile` Playwright pin was synced from the drifted `1.60.0` to `1.64.1` to match `@playwright/test@^1.64.1`. Shipped versions: `@tsconfig/node26` `^26.0.1`, `@types/node` `^26.6.6`.
