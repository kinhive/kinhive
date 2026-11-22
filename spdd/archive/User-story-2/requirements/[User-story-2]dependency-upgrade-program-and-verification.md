# User Story 2: Dependency Upgrade Program and Verification

## Status

- State: Done
- Readiness: All phases complete
- Priority: Medium

## Story

As a maintainer, I want a phased dependency-upgrade workflow, so that security and compatibility improvements land safely with repeatable verification.

## Scope

- Workspace Node dependencies (`pnpm`)
- Backend Rust crates (`cargo update` lockfile refresh)
- Optional major migrations (`@types/node` v25, `lint-staged` v17)

## Acceptance Criteria

- [x] Safe patch/minor updates applied and verified.
- [x] Major upgrade candidates are tracked with explicit go/no-go criteria.
- [x] Verification checklist is green after each phase.
- [x] Upgrade decisions and risks are documented.

## Delivery Phases

### Phase 1: Safe Updates (Patch/Minor)

- [x] Run workspace package updates within semver ranges.
- [x] Run cargo lockfile updates for backend.
- [x] Verify:
  - `pnpm build`
  - frontend unit/integration tests and primary Playwright E2E
  - `pnpm test:e2e:backend`
  - `cargo clippy --manifest-path packages/backend/Cargo.toml -- -D warnings`
  - `cargo test --manifest-path packages/backend/Cargo.toml`

#### 2026-05-09 Safe Refresh

- [x] `pnpm update -r` applied current semver-compatible workspace updates:
  - Root: `@types/node` 24.12.2 -> 24.12.3, `turbo` 2.9.8 -> 2.9.12, `typescript-eslint` 8.59.1 -> 8.59.2.
  - Web: `@tanstack/query-core` 5.98.0 -> 5.100.9, `dotenv` 17.4.0 -> 17.4.2, `zod` 4.3.6 -> 4.4.3, `@tailwindcss/postcss` 4.2.2 -> 4.3.0, `autoprefixer` 10.4.27 -> 10.5.0, `postcss` 8.5.8 -> 8.5.14, `tailwindcss` 4.2.2 -> 4.3.0, `vite` 8.0.3 -> 8.0.11.
- [x] `cargo update --manifest-path packages/backend/Cargo.toml` applied 19 compatible lockfile updates, including `tokio` 1.52.1 -> 1.52.3, `tower-http` 0.6.8 -> 0.6.10, and `utoipa` 5.4.0 -> 5.5.0.
- [x] Post-refresh discovery:
  - `pnpm outdated --compatible -r`: no remaining semver-compatible workspace updates.
  - `cargo update --manifest-path packages/backend/Cargo.toml --dry-run`: no remaining compatible lockfile updates.
  - `pnpm outdated -r`: deferred candidates after the safe refresh were `@types/node` v25, `lint-staged` v17, `@ripple-ts/vite-plugin` 0.3.52, and `ripple` 0.3.52.
  - `pnpm test:frontend` currently includes the compose Playwright spec and requires peer web services on `localhost:3000`/`3002`; without those services it fails with `ERR_CONNECTION_REFUSED`. Use the explicit frontend verification commands in the log below for local non-compose validation.

### Phase 2: `vitest` v4 Migration Decision

- [x] Current workspace is already on `vitest` v4.1.5.
- [x] Keep v4 approved while frontend unit, integration, and backend e2e Vitest suites remain green.
- [x] No separate prototype branch is needed unless a future v4 minor introduces runtime/config breakage.

### Phase 3: Node Types Alignment

- [x] Keep `@types/node` on v24 while the workspace targets Node 24 config and runtime assumptions.
- [x] Go criteria for v25: runtime/tooling plan explicitly moves to Node 25 or newer and `pnpm build`, `pnpm test:frontend`, `pnpm test:e2e:backend`, and Storybook build pass with the new ambient types.
- [x] No-go criteria for v25: CI/runtime remains Node 24, generated OpenAPI/types output changes unexpectedly, or TypeScript 6/tooling peers report new incompatibilities.

### Phase 4: Deferred Exact/Major Candidates

- [x] `lint-staged` v17: upgraded after release-note review confirmed the local Node 24 and Git 2.52 toolchain satisfies the new floors.
- [x] `@ripple-ts/vite-plugin`/`ripple` 0.3.52: upgraded together after explicit maintainer approval because both are exact-pinned 0.x runtime/compiler dependencies.

### Phase 5: Tailwind Syntax Modernization

- [x] Audit complete: no legacy syntax found. Project already uses v4-native `@import "tailwindcss"`, `@source` directives, CSS custom properties, `@layer` — no `@apply`, `@screen`, `theme()`, or `tailwind.config.*` files exist.

## Verification Log

- 2026-05-09 safe refresh:
  - `pnpm format:check`: passed.
  - `pnpm lint`: passed.
  - `pnpm build`: passed.
  - `pnpm --filter @kinhive/web test:unit`: 21 files, 120 tests passed.
  - `pnpm --filter @kinhive/web test:integration`: 1 file, 5 tests passed.
  - `pnpm exec playwright test test_search_ui.spec.ts`: primary E2E passed.
  - `pnpm test:e2e:backend`: 1 file, 31 tests passed.
  - `cargo clippy --manifest-path packages/backend/Cargo.toml -- -D warnings`: passed.
  - `cargo test --manifest-path packages/backend/Cargo.toml`: passed.
  - `pnpm --filter @kinhive/web build-storybook`: passed.
  - LSP diagnostics: no diagnostics for root `package.json`; package-local `package.json` diagnostics could not run because the Biome executable is not on the LSP server path, and no LSP server is configured for Markdown or TOML.
- 2026-05-09 Ripple follow-up:
  - `@ripple-ts/vite-plugin` 0.3.42 -> 0.3.52 and `ripple` 0.3.42 -> 0.3.52.
  - `pnpm build:web`: passed; production `main.js` increased from about 105 kB to about 373 kB, so bundle size should be watched in future Ripple updates.
  - `pnpm --filter @kinhive/web test:unit`: 21 files, 120 tests passed.
  - `pnpm --filter @kinhive/web test:integration`: 1 file, 5 tests passed.
  - `pnpm --filter @kinhive/web build-storybook`: passed.
  - `pnpm exec playwright test test_search_ui.spec.ts`: primary E2E passed.
  - `pnpm outdated -r`: remaining candidates were `@types/node` v25 and `lint-staged` v17.
- 2026-05-09 `lint-staged` follow-up:
  - `lint-staged` 16.4.0 -> 17.0.3.
  - v17 requires Node >=22.22.1 and Git >=2.32.0; local verification used Node 24.12.0 and Git 2.52.0.
  - Existing inline `package.json` lint-staged config avoids the v17 YAML optional dependency migration concern.
  - `pnpm exec lint-staged`: passed with `package.json` staged, exercising the configured prettier and eslint tasks.
  - `pnpm lint`: passed.
  - `pnpm format:check`: passed.
  - `pnpm outdated -r`: remaining candidate is `@types/node` v25, deferred by the Node 24 runtime criteria above.

## Out of Scope

- Runtime Node major upgrade itself.

## Related Artifacts

- `package.json`
- `packages/web/package.json`
- `pnpm-lock.yaml`
- `Cargo.lock`
- `packages/backend/Cargo.toml`

## Archive

- archived: 2026-10-28
