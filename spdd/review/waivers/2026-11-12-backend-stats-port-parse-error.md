## 2026-11-12 — fix(backend): return contextual error instead of panicking on invalid BACKEND_STATS_PORT

- **Author:** autonomous-maintenance-agent
- **Scope:** `packages/backend/src/lib.rs`, `packages/backend/src/startup.rs`, `specs/operator-auth.md` (`OPAUTH-007`).
- **Why lightweight:** Contained reliability fix replacing `.parse::<u16>().unwrap()` in `kinhive_backend::run()` (`packages/backend/src/lib.rs:115-118`) with `startup::parse_stats_port`, which defaults unset/blank `BACKEND_STATS_PORT` to `46815` and returns a descriptive `anyhow::Error` naming `BACKEND_STATS_PORT` on malformed or `0` values instead of panicking after opening Iroh/SQLite resources.
- **Verification:** `cargo fmt --manifest-path packages/backend/Cargo.toml --all -- --check`, `CARGO_INCREMENTAL=0 cargo clippy --manifest-path packages/backend/Cargo.toml --tests -- -D warnings`, `CARGO_INCREMENTAL=0 pnpm test:backend:fast`, `pnpm format:check`, and `pnpm check:spec-links`.
