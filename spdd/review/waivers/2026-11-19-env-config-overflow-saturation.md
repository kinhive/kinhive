## 2026-11-19 — fix(backend): saturate extreme env-derived config arithmetic

- Scope: `packages/backend/src/config.rs` (apply-batch MiB→byte multiply), `packages/backend/src/services/compaction.rs` (idle/interval/event-threshold comparisons, extracted pure `compaction_due`), `packages/backend/src/services/invite_retention.rs` (retention cutoff), plus their unit tests.
- Why lightweight: bugfix — saturating conversions replace three spots where an operator-set env value panics (`multiply with overflow`, `TimeDelta::days out of bounds`) or wraps a `u64` threshold negative, which would compact on every idle tick. No spec, API, or behavior change inside documented ranges.
- Risk check: `cargo fmt --all --check`, `cargo clippy --workspace --tests -- -D warnings`, `pnpm lint`, `pnpm format:check` clean; `pnpm test:backend:fast` 337/337 pass. New tests panic on main and pass on the branch.
- Follow-up: `start_compaction_loop`'s tick period (`compaction_idle_threshold_secs`) is left as-is — a huge value just means the loop effectively never wakes, matching what the operator asked for.
- Review: per PR feedback, `from_env` emits one `tracing::warn` per env override beyond its representable range (`warn_unrepresentable`), so a saturated clamp is visible at startup instead of silent.
