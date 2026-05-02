# Dependency Upgrades Plan

## Overview

Audit date: 2026-05-02. All current versions vs latest available.

## Node.js / npm Packages

### Major Version Bumps (Breaking Changes Expected)

| Package     | Current  | Latest | Notes                                                                                                                                                                                                                                                     |
| ----------- | -------- | ------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| vitest      | ^3.2.4   | 4.1.5  | Major bump. v4 dropped Node 18 support, new `@vitest/node` runner, changed config resolution. Migration: update imports, check vitest.config for deprecated options. See [vitest v4 changelog](https://github.com/vitest-dev/vitest/releases/tag/v4.0.0). |
| @types/node | ^24.12.0 | 25.6.0 | Major: aligns with Node 25 types. Migration: check for removed/changed API typings if upgrading Node runtime.                                                                                                                                             |

### Minor/Patch Bumps (Non-Breaking)

| Package              | Current  | Latest  | Bump  |
| -------------------- | -------- | ------- | ----- |
| vite                 | ^8.0.3   | 8.0.10  | patch |
| typescript           | ^6.0.2   | 6.0.3   | patch |
| tailwindcss          | ^4.2.2   | 4.2.4   | patch |
| @tailwindcss/postcss | ^4.2.2   | 4.2.4   | patch |
| postcss              | ^8.5.8   | 8.5.13  | patch |
| turbo                | ^2.9.3   | 2.9.7   | patch |
| zod                  | ^4.3.6   | 4.4.2   | minor |
| @tanstack/query-core | ^5.98.0  | 5.100.8 | minor |
| dotenv               | ^17.4.0  | 17.4.2  | patch |
| autoprefixer         | ^10.4.27 | 10.5.0  | minor |

### Already Latest

| Package                | Version                  |
| ---------------------- | ------------------------ |
| ripple                 | 0.3.42                   |
| @ripple-ts/vite-plugin | 0.3.42                   |
| @tsrx/eslint-plugin    | 0.3.42                   |
| @tsrx/prettier-plugin  | 0.3.42                   |
| @tsrx/eslint-parser    | 0.3.42                   |
| @playwright/test       | ^1.59.1 (latest: 1.59.1) |
| happy-dom              | ^20.9.0 (latest: 20.9.0) |
| eslint                 | ^10.3.0 (latest: 10.3.0) |
| prettier               | ^3.8.3 (latest: 3.8.3)   |
| concurrently           | ^9.2.1 (latest: 9.2.1)   |
| husky                  | ^9.1.7 (latest: 9.1.7)   |
| lint-staged            | ^16.4.0 (latest: 16.4.0) |
| openapi-typescript     | ^7.13.0 (latest: 7.13.0) |
| @eslint/js             | ^10.0.1 (latest: 10.0.1) |
| typescript-eslint      | ^8.59.1 (latest: 8.59.1) |
| eslint-config-prettier | ^10.1.8 (latest: 10.1.8) |
| eslint-plugin-import-x | ^4.16.2 (latest: 4.16.2) |

## Rust Crates (SemVer-Compatible Updates)

These are all within `cargo update` range (no Cargo.toml changes needed):

| Crate        | Current | Available |
| ------------ | ------- | --------- |
| axum         | 0.8.8   | 0.8.9     |
| axum-macros  | 0.5.0   | 0.5.1     |
| cedar-policy | 4.9.1   | 4.10.0    |
| hyper        | 1.8.1   | 1.9.0     |
| tokio        | 1.50.0  | 1.52.1    |
| uuid         | 1.22.0  | 1.23.1    |
| libc         | 0.2.183 | 0.2.186   |
| rustls       | 0.23.37 | 0.23.40   |

Plus ~70 transitive dependency updates.

## Migration Steps

### Phase 1: Safe Updates (patch/minor, no breaking changes)

```bash
# Node packages - update ranges already cover these
pnpm update

# Rust crates - lockfile-only update
cargo update --manifest-path packages/backend/Cargo.toml
```

Verification:

- [ ] `pnpm build` passes
- [ ] `pnpm test:frontend` passes
- [ ] `pnpm test:e2e:backend` passes
- [ ] `cargo clippy -- -D warnings` clean
- [ ] `cargo test --manifest-path packages/backend/Cargo.toml` passes

### Phase 2: vitest v3 → v4 Migration

Breaking changes in vitest v4:

1. Node 18 dropped — we're on Node 24, so no issue
2. New test runner architecture — verify vitest.config.mts compatibility
3. `--reporter` defaults changed
4. Some snapshot format changes
5. `pool` configuration renamed

Migration:

```bash
pnpm add -D vitest@^4.1.5 -w
pnpm add -D vitest@^4.1.5 --filter @kinhive/web
```

Then:

- [ ] Run all test suites, fix any snapshot mismatches
- [ ] Check `vitest.config.mts` for deprecated options
- [ ] Verify `@vitest-environment happy-dom` directive still works

### Phase 3: @types/node v24 → v25

Only upgrade if/when Node.js runtime is also upgraded to v25. Currently running Node 24.

### Phase 4: Tailwind v4 CSS Shorthand Migration

Not a version upgrade but a syntax modernization. v4 supports both syntaxes, but the shorter form is recommended:

- `text-[var(--color-x)]` → `text-(--color-x)`
- `bg-[var(--color-x)]` → `bg-(--color-x)`
- `border-[var(--color-x)]` → `border-(--color-x)`

~172 instances across component files. Can be done via sed or find-and-replace.
