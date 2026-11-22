# Dependency & Upgrade Risk Plan: kinhive (kinhive)

Snapshot: HEAD `6580bf6` (ci: quiet-window master batches and a cheap PR gate), 2026-10-31. Evidence came from repo files plus two read-only probes: `pnpm outdated -r` (run in the repo; it only reads the registry) and `cargo update --dry-run --verbose` (run on a **scratch copy** of `Cargo.toml`/`Cargo.lock` under opus-burn/, so the repo lockfile was never touched).

## 1. Pinning posture (as found at HEAD)

| Surface                | Posture                                                                                                | Evidence                                                                                                                                                                      |
| ---------------------- | ------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Rust toolchain         | **Floating** `stable`                                                                                  | `rust-toolchain.toml:2`; CI `dtolnay/rust-toolchain@stable` (`.github/workflows/ci.yml:59,110,185`); builder image `rust:slim` with no tag (`packages/backend/Dockerfile:3`)  |
| Rust edition           | 2024                                                                                                   | `packages/backend/Cargo.toml:4`                                                                                                                                               |
| Cargo deps             | Caret ranges, locked by `Cargo.lock` (538 packages); CI uses `--locked` nowhere                        | `packages/backend/Cargo.toml:7-35`                                                                                                                                            |
| Node                   | Major only, `24`                                                                                       | `.nvmrc:1`, `packages/web/Dockerfile:3,28`, devcontainer `typescript-node:24-bookworm` (`.devcontainer/Dockerfile:1`). The local host runs node 26.12.1, which drifts from 24 |
| pnpm                   | Exact `pnpm@10.33.0`                                                                                   | `package.json:5`, `packages/web/package.json:5`; CI parses it (`ci.yml:37-50`) and installs with `--frozen-lockfile` (`ci.yml:64,123`)                                        |
| JS exact pins          | `ripple`/`@ripple-ts/*`/`@tsrx/*` `0.3.65`, `typescript 6.0.3`, `@biomejs/biome 2.4.15`, LSPs          | `packages/web/package.json:19,22`; `package.json:49,53-58,61,72,74,77`                                                                                                        |
| JS overrides           | Six transitive security-style overrides (`ws`, `devalue`, `fast-uri`, …)                               | `package.json:80-87`                                                                                                                                                          |
| Build-script allowlist | `onlyBuiltDependencies` exists in two places (root `package.json:88-90` and `pnpm-workspace.yaml:4-9`) | With pnpm 10, workspace yaml is canonical, so the root copy can drift silently                                                                                                |
| Automation             | Dependabot runs weekly for npm, cargo, actions, and devcontainers, with patch/minor groups             | `.github/dependabot.yml:9-55`                                                                                                                                                 |

### Critical gap: Dependabot auto-merge is gated only by lint

- `dependabot-auto-approve.yml:25-51` approves each `semver-patch`/`semver-minor` PR and adds the `automerge` label.
- `dependabot-auto-merge.yml:16-18,54-60` squash-merges on any successful **pull_request** CI run.
- On `pull_request`, CI runs only `lint-and-format` (`ci.yml:31`). It does no build, no `cargo check`, and no tests. `quality-and-unit` is `if: github.event_name != 'pull_request'` (`ci.yml:80`), and the integration/docker jobs depend on it (`ci.yml:155,228`).
- Dependabot classifies a `0.x` minor such as `iroh-blobs 0.103 -> 0.104` or `ripple 0.3 -> 0.6` as `semver-minor`. Under Cargo/npm semver, a 0.x minor bump is a **breaking** change. Today those PRs get auto-approved and merged with only `eslint`/`prettier`/`cargo fmt` behind them. A broken build shows up only at the next quiet-window master run (`ci.yml:4-8`).

## 2. Outdated surface

### Cargo (`cargo update --dry-run`, scratch copy)

Semver-compatible lock refresh: 15 packages, all transitive (`wasm-bindgen*` 0.2.129→0.2.130, `js-sys`/`web-sys`, `log`, `rustix`, `notify-types` 2.1→2.2, `openssl-probe`, `ctutils`, `utf8_iter`, `unicode-width`). Low risk.

Incompatible (requires a manifest edit):

| Crate                      | Locked     | Available | Manifest                        | Risk                                                                                                                                            |
| -------------------------- | ---------- | --------- | ------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------- |
| `utoipa`                   | 5.5.0      | **6.0.0** | `Cargo.toml:33` (`axum_extras`) | **High**: generates `openapi.json`, which `check:openapi:generated` (`package.json:20,43`) and the web zod/TS types consume                     |
| `tower-http`               | 0.6.11     | 0.7.1     | `Cargo.toml:30` (`cors`)        | Medium: CORS layer API; must stay compatible with `axum 0.8.9`                                                                                  |
| `rusqlite`                 | 0.39.0     | 0.41.1    | `Cargo.toml:22` (`bundled`)     | Medium-high: bundled SQLite bump; migration tests exist (`package.json:41`)                                                                     |
| `iroh-blobs`               | 0.103.1    | 0.104.0   | `Cargo.toml:18`                 | **High**: 0.x; must move with `iroh 1.4.1`/`iroh-docs 0.101`/`iroh-gossip 0.101` (`Cargo.toml:16-20`). Check whether 0.104 needs a newer `iroh` |
| `matchit`, `generic-array` | transitive | —         | —                               | Pinned by axum/crypto deps; nothing to do                                                                                                       |

### pnpm (`pnpm outdated -r`)

- **Patch/minor (low risk):** `@tailwindcss/postcss`/`tailwindcss` 4.3.0→4.3.3, `postcss` 8.5.32, `storybook` 10.6.5, `@storybook/html-vite` 10.4.1→10.6.5 (out of sync with `storybook` 10.6.3, so align them), `turbo` 2.11.10, `@tanstack/query-core` 5.105.0, `autoprefixer` 10.6.2, `eslint` 10.14.0, `typescript-eslint` 8.72.1, `@playwright/cli` 0.1.23.
- **Exact-pinned minor:** `@biomejs/biome` 2.4.15→2.6.4. It is not wired into any script (`package.json:7-46`), so it is either cheap to bump or a removal candidate.
- **Major (breaking):** `typescript` 6.0.3→**7.0.2** (high risk: `tsrx-tsc` build step `packages/web/package.json:7`, `@tsrx/typescript-plugin` and `typescript-eslint` must support it), `dotenv` 17→18 (runtime dep, `packages/web/package.json:21`), `concurrently` 9→10 (`dev:all`), `@types/node` 24→26 (keep it **matched to `.nvmrc` 24**, so hold), `typescript-language-server` 5→6, `yaml-language-server` 1→2.
- **0.x framework set:** `ripple` + `@ripple-ts/vite-plugin` 0.3.65→0.6.1, `@ripple-ts/language-server` →0.3.124, `@tsrx/*` 0.3.65→0.6.3. This is the **highest-risk JS item**: the UI framework, compiler, ESLint parser, and Prettier plugin all move together.
- `web-tree-sitter` 0.26→0.27 (0.x, tooling only).

## 3. Sequenced upgrade order with test gates

Each step is a separate PR. "Full gate" = the master CI suite run locally or through `workflow_dispatch`: `pnpm lint && pnpm format:check && cargo clippy -- -D warnings && pnpm build:web && pnpm test:backend && cargo test -- --ignored memory_budget && pnpm test:ci` (`ci.yml:126-146`, `:218-222`), plus `test:e2e:docker` when runtime images change.

| #   | Step                                                                                                                                                                                    | Gate (must pass before the next step)                                                                                                                                                      |
| --- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| 0   | **Harden the pipeline first** (patch below): stop auto-approving 0.x, ignore iroh-* minors, group ripple/tsrx, add a compile/build gate to Dependabot PRs                               | Open a test Dependabot PR and confirm a 0.x bump gets no `automerge` label                                                                                                                 |
| 1   | Pin the toolchain: `rust-toolchain.toml` `channel = "1.xx"` plus matching `rust:1.xx-slim` (`Dockerfile:3`); add `--locked` to CI cargo commands                                        | `cargo clippy -D warnings` + `pnpm test:backend:fast` (catches new-lint breakage from a floating stable)                                                                                   |
| 2   | Cargo semver-compatible refresh (`cargo update`, 15 transitive crates)                                                                                                                  | `cargo clippy -D warnings` + `pnpm test:backend`                                                                                                                                           |
| 3   | JS patch/minor batch (tailwind, postcss, storybook aligned to 10.6.x, turbo, eslint, typescript-eslint, tanstack, autoprefixer, playwright/cli)                                         | `pnpm lint && pnpm build:web && pnpm test:frontend:unit && pnpm test:frontend:integration && pnpm build-storybook`                                                                         |
| 4   | `rusqlite` 0.39→0.41                                                                                                                                                                    | `pnpm test:backend:migrations` + `pnpm test:backend:integ` + `test:e2e:docker` (bundled SQLite in the distroless image)                                                                    |
| 5   | `tower-http` 0.6→0.7 (only if axum 0.8 is compatible)                                                                                                                                   | `pnpm test:backend` + `pnpm test:e2e:quick` (CORS between web:3000 and backend:46815)                                                                                                      |
| 6   | `utoipa` 5→6                                                                                                                                                                            | `pnpm generate:openapi && pnpm check:openapi:generated` (expect generated diffs; review them) + `pnpm test:frontend`                                                                       |
| 7   | iroh set (`iroh`, `iroh-blobs`, `iroh-docs`, `iroh-gossip`) moved **together**, by hand                                                                                                 | `pnpm test:backend` + `memory_budget` ignored tests (`ci.yml:148-149`; iroh is the memory-heavy crate per `Cargo.toml:13-15`) + `dev:peer1`/`dev:peer2` two-peer smoke + `test:e2e:docker` |
| 8   | JS dev-tool majors: `concurrently` 10, LSPs, `dotenv` 18 (runtime: verify `src/server.mts` env loading)                                                                                 | `pnpm dev:all` smoke + `pnpm test:frontend:integration`                                                                                                                                    |
| 9   | ripple/tsrx 0.3→0.6 as one PR (`ripple`, `@ripple-ts/*`, `@tsrx/*`)                                                                                                                     | Full gate + `test:e2e:ui-smoke` + Storybook build; expect source migrations                                                                                                                |
| 10  | `typescript` 7 **after** step 9 and only once `@tsrx/typescript-plugin`/`typescript-eslint` declare support                                                                             | Full gate; `tsrx-tsc --noEmit` must remain clean                                                                                                                                           |
| —   | Node 24→26 + `@types/node` 26: **defer**. Node 24 is the active LTS. Move `.nvmrc`, both web Dockerfile `ARG`s, the devcontainer, and `@tsconfig/node24` in one PR when it is scheduled | Full gate + `test:e2e:docker`                                                                                                                                                              |

## 4. Proposed patch (not applied)

A config sketch touches three files:

- `.github/dependabot.yml`: a `ripple-tsrx` group (placed before `npm-patch-minor`, because the first matching group wins) and `ignore` of `iroh*` semver-minor updates.
- `.github/workflows/dependabot-auto-approve.yml`: skip approve/label when `previous-version` starts with `0.`.
- `.github/workflows/ci.yml`: a `Dependabot Build Gate` step in `lint-and-format` that runs only for `dependabot/` branches (`cargo check --all-targets --locked` + `pnpm build:web`), so the cheap human-PR gate is unchanged.

`git apply --check` passed against scratch copies of the three files. I did not parse the edited YAML (PyYAML is not available here), and the workflows were not exercised. Caveat: `lint-and-format` has no `Swatinem/rust-cache`, so a cold `cargo check` of iroh/cedar adds minutes to Dependabot PRs. Accept that, or add the cache step.

## 5. Remaining / not done in this installment

- Changelog review per incompatible crate (utoipa 6, tower-http 0.7, rusqlite 0.40/0.41, iroh-blobs 0.104 → iroh requirement) and for ripple 0.4–0.6/TS 7.
- `cargo audit`/`cargo deny` and `pnpm audit` advisory scan; re-justify each `pnpm.overrides` entry (`package.json:80-87`) and drop stale ones.
- Review the GitHub Actions major-tag pins (`@v6`, `@v9`, `@v2`) vs SHA pinning.
- Remove the duplicated `onlyBuiltDependencies` (root `package.json:88-90` vs `pnpm-workspace.yaml:4-9`).
