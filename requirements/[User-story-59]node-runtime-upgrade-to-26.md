# User Story 59: Node Runtime Upgrade to Node 26

## Status

- State: Draft
- Readiness: Defined; blocked on upstream `@tsconfig/node26` + `@types/node@26` becoming available, and on Node 26 reaching LTS (scheduled for October 2026 per Node's release schedule).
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

## Verification

- [ ] `pnpm install --frozen-lockfile` succeeds on a fresh checkout.
- [ ] `node --version` inside the rebuilt devcontainer prints `v26.x.x`.
- [ ] `pnpm build` (web + backend) passes.
- [ ] `pnpm lint` and `pnpm format:check` pass with no new errors.
- [ ] `pnpm test:frontend:unit` and `pnpm test:frontend:integration` pass.
- [ ] `pnpm test:backend` passes (Node version doesn't affect Rust build, but the test orchestration is npm-driven).
- [ ] `pnpm test:e2e:quick` passes — Playwright must work against the new Node.
- [ ] Pre-commit hooks (`scripts/hooks/advisory-spdd-lint-ast.mjs` in particular, which uses `web-tree-sitter` via dynamic `import()`) still execute on a real commit.
- [ ] CI green on the PR branch.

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

- [ ] All five Node 24 pin sites listed in **Problem** now reference Node 26.
- [ ] `@tsconfig/node24` is removed from `package.json`; `@tsconfig/node26` is the only `@tsconfig/node*` entry.
- [ ] `@types/node` is on `^26.x`.
- [ ] CI passes on the PR.
- [ ] Devcontainer rebuilds and produces a working environment with `node --version` printing `v26.x.x`.
- [ ] No new SPDD waivers are introduced by this PR (the changes are mechanical and don't alter behavior).
