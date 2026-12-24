## 2026-12-24 — fix(deps): adapt sync/name_map.rs to clippy::unnecessary_as_slice (Dependabot #112)

- Scope: `packages/backend/src/sync/name_map.rs` — `claimed_children` drops the redundant `.as_slice()` on `local` (`local.strip_prefix(prefix.as_slice())` instead of `local.as_slice().strip_prefix(...)`).
- Why lightweight: lint-only adaptation for the Rust stable 1.101.0 toolchain, whose `clippy::unnecessary_as_slice` fails the `Quality And Unit Tests` job under `-D warnings`; the branch also carries Dependabot #112's `Cargo.lock` bump of 9 crates, unchanged. No behaviour, API or dependency-semantics change: `LocalRelPath` derefs to `[u8]`, so `strip_prefix` resolves the same slice.
- Risk check: `cargo +1.101.0 clippy --workspace -- -D warnings` exits 0 after the fix (fails at `packages/backend/src/sync/name_map.rs:101:22` before it); pre-commit hooks (`cargo fmt --all --check`, `cargo clippy --workspace --tests -- -D warnings`, unit tests, openapi-generate) pass on the commit.
- Follow-up: none; replaces Dependabot PR #112 on branch `fix/dependabot-112`.
