## 2026-12-17 — ci: add Rust backend to CodeQL analysis matrix

- Scope: `.github/workflows/codeql.yml`
- Why lightweight: CI workflow change adding the `rust` language to the existing CodeQL matrix with `build-mode: none`; no product code, spec or API touched.
- Risk check: `rustup` and `cargo` are preinstalled on `ubuntu-latest`; the `Cargo.toml` workspace at the repo root supplies the analysis database without a build. Timeout stays at 30 minutes and is re-checked against the PR's CodeQL run.
- Follow-up: none.
