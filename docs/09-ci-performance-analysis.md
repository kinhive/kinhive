# CI & Local Build Performance Analysis

Analysis of opportunities to reduce build/test cycle times without enabling
incremental Rust compilation (which was found too flaky in this codebase).

## Current Bottlenecks

| Phase                    | Typical Duration   | Bottleneck                     |
| ------------------------ | ------------------ | ------------------------------ |
| Rust compilation (clean) | ~4-6 min           | Full rebuild every CI run      |
| Integration tests        | ~13s               | Iroh endpoint startup per test |
| Link time                | ~20-30s per binary | Default linker (ld)            |
| Docker image build       | ~8-10 min          | No layer caching for deps      |

## Recommendations

### HIGH Priority (Likely >30% improvement)

#### 1. Use `mold` linker

The `mold` linker is significantly faster for large Rust binaries. Add to
`.cargo/config.toml`:

```toml
[target.x86_64-unknown-linux-gnu]
linker = "clang"
rustflags = ["-C", "link-arg=-fuse-ld=mold"]
```

Install in devcontainer/CI: `apt-get install mold` or download from GitHub.
Expected: 30-50% reduction in link time.

#### 2. Use `cargo-nextest` for test execution

`cargo-nextest` runs tests in parallel processes with better scheduling:

```yaml
- run: cargo nextest run --manifest-path packages/backend/Cargo.toml
```

Expected: 20-40% faster test suites (especially integration tests).

#### 3. Shared Rust cache between CI jobs

Use `Swatinem/rust-cache@v2` with a shared key between clippy and test jobs so
compilation artifacts are reused:

```yaml
- uses: Swatinem/rust-cache@v2
  with:
    shared-key: "ci-main"
    workspaces: "packages/backend -> target"
```

#### 4. Optimize dev profile dependencies

Heavy deps (e.g., rusqlite, iroh-\*) benefit from optimization even in dev:

```toml
[profile.dev.package."*"]
opt-level = 1

[profile.dev.package.rusqlite]
opt-level = 2

[profile.dev.package.iroh]
opt-level = 2
```

This trades slightly longer initial compile for much faster test execution.

### MEDIUM Priority

#### 5. `sccache` in CI

Mozilla's `sccache` provides a compilation cache that works even for clean builds
across different commits (when source hasn't changed):

```yaml
env:
  SCCACHE_GHA_ENABLED: "true"
  RUSTC_WRAPPER: "sccache"
```

#### 6. Combine clippy and test compilation

Currently (if running separately), clippy and `cargo test` do independent
compilation. Running clippy with `--tests` flag and sharing the target directory
avoids double compilation:

```yaml
- run: cargo clippy --manifest-path packages/backend/Cargo.toml --tests -- -D warnings
- run: cargo test --manifest-path packages/backend/Cargo.toml
```

#### 7. Cache Playwright browsers

If E2E tests download browsers each run, cache the browser installation:

```yaml
- uses: actions/cache@v4
  with:
    path: ~/.cache/ms-playwright
    key: playwright-${{ hashFiles('pnpm-lock.yaml') }}
```

### Docker Build Optimization

#### 8. Use `cargo-chef` for layer caching

`cargo-chef` creates a dependency-only build layer:

```dockerfile
FROM rust:1.85 AS chef
RUN cargo install cargo-chef

FROM chef AS planner
COPY packages/backend/ .
RUN cargo chef prepare --recipe-path recipe.json

FROM chef AS builder
COPY --from=planner /app/recipe.json recipe.json
RUN cargo chef cook --release --recipe-path recipe.json
COPY packages/backend/ .
RUN cargo build --release
```

Expected: Rebuilds only when `Cargo.toml`/`Cargo.lock` change → deps cached.

#### 9. Release profile optimization

```toml
[profile.release]
lto = "thin"       # faster than full LTO, still good optimization
codegen-units = 1  # better optimization, slower compile
strip = true       # smaller binary
```

### Local Development

#### 10. Workspace-level `rust-analyzer` configuration

In `.vscode/settings.json`, limit rust-analyzer to check-on-save rather than
full clippy:

```json
{
	"rust-analyzer.check.command": "check",
	"rust-analyzer.check.extraArgs": [
		"--manifest-path",
		"packages/backend/Cargo.toml"
	]
}
```

## Implementation Order

1. **mold linker** — immediate win, no risk, add to devcontainer + CI
2. **cargo-nextest** — immediate win for test phase
3. **rust-cache in CI** — standard practice, minimal setup
4. **dev profile optimization** — test execution speed for integration tests
5. **sccache** — diminishing returns if rust-cache is already in place
6. **cargo-chef** — Docker-specific, high value for production deployments

## Estimated Impact

| Change          | Time Saved               | Confidence |
| --------------- | ------------------------ | ---------- |
| mold linker     | 10-15s per build         | High       |
| cargo-nextest   | 5-10s per test run       | High       |
| rust-cache      | 2-4 min per CI run       | High       |
| dev profile opt | 5-8s per test run        | Medium     |
| sccache         | 1-2 min per CI run       | Medium     |
| cargo-chef      | 4-6 min per Docker build | High       |

Combined: **3-7 minute reduction** per CI pipeline (from ~10 min to ~4-6 min).
