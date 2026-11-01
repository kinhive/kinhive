## 2026-10-21 — Tier-1 dependency update (`cargo update` + `pnpm update`)

- Scope: Cargo.lock, package.json, pnpm-lock.yaml
- Why lightweight: Tier-1 dependency update, all bumps stay within declared semver ranges (no majors, no pre-releases). No source changes; only lockfiles and caret ranges in package.json move.
- Risk check: Full backend verification green — `cargo fmt --check` clean, `cargo clippy --tests -- -D warnings` clean, `cargo nextest` 332 passed / 7 skipped / 0 failed. Frontend `pnpm lint` clean and `pnpm --filter @kinhive/web test:unit` 123 passed / 0 failed. No behavior change — lockfile-only.
- Follow-up: Prettier bumped 3.8.3 → 3.9.10 which reformats union types (e.g. `types.mts`), so `pnpm format:check` now flags 20 pre-existing `.tsrx`/`.mts` files (not touched by this commit). Run a separate `pnpm format` pass (or pin prettier) in a follow-up commit.
