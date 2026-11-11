# CI & Local Build Performance

Where each build-time lever lives in this repository, and which levers are not
shipped. Paths are relative to the repository root; line numbers refer to the
default branch.

## Pipeline shape

`.github/workflows/ci.yml` runs five jobs:

| Job                            | Trigger                                    | Work                                                          |
| ------------------------------ | ------------------------------------------ | ------------------------------------------------------------- |
| `Lint And Format`              | non-draft pull requests                    | eslint, prettier, `cargo fmt --check`                         |
| `Quality And Unit Tests`       | default-branch dispatch                    | lint, clippy, web build, `nextest --lib`, memory-budget tests |
| `Integration And E2E Tests`    | after `Quality And Unit Tests`             | `nextest --profile ci --test '*'`, then `pnpm test:ci`        |
| `Docker Build And Compose E2E` | after `Quality And Unit Tests`             | image builds, compose stack, `@docker` Playwright suite       |
| `Docker Image Publish`         | after both heavy jobs, default branch only | tags and pushes `ghcr.io/<repo>-backend` and `-web`           |

A pull request pays for the lint gate only (`ci.yml:30`), and a draft pull request
runs nothing. Default-branch runs are dispatched once the branch has been quiet for
three hours (`ci.yml:4-8`), so the batching wait costs no Actions minutes.

## Levers

### 1. `mold` linker — shipped

`.cargo/config.toml` sets, for `x86_64-unknown-linux-gnu`, `linker = "clang"` and
`rustflags = ["-C", "link-arg=-fuse-ld=mold"]`. The devcontainer image installs
`mold` (`.devcontainer/Dockerfile:5`), and both Rust CI jobs install it before the
first cargo call (`ci.yml:113-114`, `ci.yml:197-198`).

The image build is the exception: `packages/backend/Dockerfile` copies the
workspace manifests and `packages/backend/src`, never `.cargo/config.toml`, so the
release link in the builder stage runs with the default linker.

### 2. `cargo-nextest` — shipped

`taiki-e/install-action@nextest` provisions the binary (`ci.yml:141`,
`ci.yml:200`). `Quality And Unit Tests` runs
`cargo nextest run --manifest-path packages/backend/Cargo.toml --lib`
(`ci.yml:145`); `Integration And E2E Tests` runs
`cargo nextest run --manifest-path packages/backend/Cargo.toml --profile ci --test '*'`
(`ci.yml:229`). `.config/nextest.toml` defines `default` (no retries, fail fast)
and `ci` (two retries, keep going after a failure). The backend test scripts run
through nextest: `test:backend`, `test:backend:fast`, `test:backend:integ`,
`test:backend:memory` and `test:backend:related`. `test:backend:migrations` keeps
`cargo test` for its two targeted migration assertions.

### 3. `Swatinem/rust-cache` — shipped

Four jobs restore and save the cache with `workspaces: .` (`ci.yml:135`,
`ci.yml:257`, `ci.yml:318`, `ci.yml:498`). The repository is one Cargo workspace
whose `target/` sits at the root (`Cargo.toml:1`), so `.` is the only workspace
path that caches anything. Only `heavy-suite` passes `key:` (`ci.yml:499`), which
the matrix legs share one job id for; the other three keep their own entry keyed
by the action on the toolchain and `Cargo.lock`. All three Rust jobs set
`CARGO_INCREMENTAL: 0` (`ci.yml:99`, `ci.yml:272`, `ci.yml:433`): incremental
state is not cached or restored.

The integration leg budgets its runner disk: it removes unused preinstalled
toolchains and prints `df -h /` around the cleanup (`ci.yml:443-451`), and builds
with `CARGO_PROFILE_DEV_DEBUG: 1` (`ci.yml:436`). That variable is Cargo's
"limited" level, not `line-tables-only` — it keeps module and function names on
top of line info, so it is WIDER than the `line-tables-only` the root
`Cargo.toml` already pins. Measured on a two-crate probe, the difference between
the manifest pin and this override is under 1% of binary size, so the override is
not what frees the runner disk; the cleanup step is. It stays because it is
hashed into the artifact cache key, and dropping it would rebuild every leg.
`Quality And Unit Tests` carries the same cleanup step (`ci.yml:275-282`).

### 4. Development profile — shipped at `opt-level = 0`

Root `Cargo.toml` sets `[profile.dev] debug = "line-tables-only"` and
`[profile.dev.package."*"] opt-level = 0`, `debug = "line-tables-only"`
(`Cargo.toml:10`, `Cargo.toml:17`). Dependencies compile unoptimised because full
codegen of `iroh` and `cedar-policy-core` at `opt-level = 1` exceeds the 2.5 GiB
cgroup limit of the small containers the backend is built in (`Cargo.toml:13`).
Line tables keep panic backtraces with file and line numbers.

### 5. `sccache` in CI — not adopted

`ci.yml` has no `sccache` step and no `RUSTC_WRAPPER`. A local cache directory does
not survive a hosted runner, and `SCCACHE_GHA_ENABLED` would duplicate the same
dependency artifacts `Swatinem/rust-cache@v2` already restores while competing for
the repository's GitHub Actions cache quota.

`sccache` remains wired for local container work: `.devcontainer/post-create.sh:47`
installs it, and `RUSTC_WRAPPER=sccache` with `SCCACHE_DIR` on a named volume
(`.devcontainer/devcontainer.json:43-44`) shares compiled dependencies across
container rebuilds.

### 6. Fuse clippy and test compilation — not adopted

`Quality And Unit Tests` runs `cargo clippy -- -D warnings` (`ci.yml:339`) in
parallel with `pnpm lint`, `pnpm format:check` and `cargo fmt --check`
(`ci.yml:331-341`), then `cargo nextest ... --lib` (`ci.yml:348`) against the same
`target/`, so dependency compilation happens once per job. Passing `--tests` to
clippy in that job would compile all 45 integration test binaries in a job that
only executes `--lib` unit tests. Test-target compilation on `main` is covered
separately by `.github/workflows/compile-check.yml:91` (`cargo check --tests`), and
the `integration` matrix leg builds the integration binaries against its own cache
entry (`ci.yml:496-499`, `ci.yml:530`).

The memory-budget step (`ci.yml:354-355`) is the exception that has to compile a
test target, and it now names the one binary it runs: `--test memory_budget`
instead of an `-E 'binary(memory_budget)'` filter. nextest applies `-E` after
building, so the filter form compiled all 46 test targets before running one;
`--test` scopes the build itself. Measured on a probe crate with three sibling
test targets: the filter form built all four binaries, `--test` built one.

### 7. Playwright browser cache — shipped

`actions/cache@v5` caches `~/.cache/ms-playwright` under
`playwright-${{ runner.os }}-${{ hashFiles('pnpm-lock.yaml') }}` with a per-OS
restore key, in both jobs that drive a browser (`ci.yml:211`, `ci.yml:275`). A
cache hit runs `playwright install-deps chromium`; a miss runs
`playwright install --with-deps chromium`.

### 8. `cargo-chef` — not adopted; the dependency layer is cached by hand

`packages/backend/Dockerfile` splits the build itself: it copies the workspace
manifests, writes dummy `main.rs`/`lib.rs`/`health-probe.rs` sources, builds the
dependency tree once, then copies the real sources and rebuilds only the workspace
crates (`Dockerfile:7-26`). The CI docker leg adds BuildKit's GHA cache for the
same layers (`cache-from`/`cache-to: type=gha,scope=backend`, `ci.yml:561-562`;
`scope=web`, `ci.yml:574-575`), and local container iteration uses hot-patching.
`cargo-chef` would re-derive that split at the cost of an extra tool build or third-party
builder image. When a new Cargo workspace member is added, its `Cargo.toml` and a
dummy `src/lib.rs` must be added to the cached stage in `packages/backend/Dockerfile`.

### 9. Release profile — shipped

Root `Cargo.toml` sets `[profile.release] lto = "thin"` and `strip = true`
(`Cargo.toml:22`). `codegen-units` stays at Cargo's default of 16;
`codegen-units = 1` is not set.

### 10. `rust-analyzer` check-only — shipped

`.vscode/settings.json` sets `"rust-analyzer.check.command": "check"`
(`.vscode/settings.json:20`) alongside the `[rust]` formatter. Workspace discovery
flows through root `Cargo.toml` rather than a hardcoded `linkedProjects` list so
additional workspace crates inherit the same save-time `cargo check` behavior while
`lefthook.yml` enforces `cargo clippy --tests -- -D warnings` at commit time.

## Measurements

This document records no unsourced figures. The one CI wall-clock measurement in
the repository is 26-31 minutes across five green runs on 2026-10-24, from the Story
43 close-out (commit `4f335f0`). That shape is one workflow per push with no
lint-only pull-request gate, so the figure does not describe the trigger shape above
and is not a baseline for it. Record the run id next to any new figure.
