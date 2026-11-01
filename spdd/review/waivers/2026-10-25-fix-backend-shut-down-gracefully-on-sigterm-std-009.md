## 2026-10-25 — fix(backend): shut down gracefully on SIGTERM (STD-009)

- Scope: packages/backend/src/lib.rs
- Why lightweight: Small root-caused fix in one place. Shutdown waited only on `ctrl_c()`, so a container SIGTERM skipped `handles.close()` and the axum graceful-shutdown path (hard kill after the grace period); `run()` now waits on CTRL+C or SIGTERM (`tokio::signal::unix` on Unix, CTRL+C elsewhere).
- Risk check: cargo fmt/clippy --tests clean; lib unit tests green (131/131). The `BACKEND_STATS_PORT` parse panic is untouched — tracked as STD-001.
- Follow-up: none.
