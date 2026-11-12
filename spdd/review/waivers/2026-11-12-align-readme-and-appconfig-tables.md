## 2026-11-12 — docs(config): align README and AppConfig env-var tables with runtime defaults

- **Author:** autonomous-maintenance-agent
- **Scope:** `packages/backend/src/config.rs`, `README.md`, `README.pl.md`.
- **Why lightweight:** Documentation-only alignment fixing drift between runtime configuration (`AppConfig::from_env` and `startup::stats_bind_hosts`) and the environment-variable / endpoint tables:
  1. `AppConfig` rustdoc table omitted `EVENT_STREAM_RETENTION_DAYS` (`90`), `COMPACTION_IDLE_THRESHOLD_SECS` (`120`), and `COMPACTION_INTERVAL_DAYS` (`30`).
  2. `README.md` and `README.pl.md` omitted `APPLY_BATCH_BYTE_BUDGET_MIB` (`256`), `PROVIDER_FAILURE_THRESHOLD` (`3`), and `GET /api/shares/{id}/available`, and still stated `BACKEND_STATS_HOST` defaulted to `127.0.0.1` (`0.0.0.0` in containers) instead of `127.0.0.1,::1` (`::` in containers, per `OPAUTH-007`).
- **Verification:** `cargo fmt --manifest-path packages/backend/Cargo.toml --all -- --check`, `CARGO_INCREMENTAL=0 cargo clippy --manifest-path packages/backend/Cargo.toml --tests -- -D warnings`, `pnpm format:check`, and `pnpm check:spec-links`.
