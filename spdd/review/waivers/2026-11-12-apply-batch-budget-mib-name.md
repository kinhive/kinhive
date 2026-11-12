## 2026-11-12 — refactor(backend): spell the apply-batch budget in MiB

- Scope: `packages/backend/src/config.rs` (`APPLY_BATCH_BYTE_BUDGET_MB` → `APPLY_BATCH_BYTE_BUDGET_MIB`, its local `apply_batch_byte_budget_mb` binding, and the two `env_overrides`/`values_are_clamped` test fixtures), `specs/sync-reconciliation.md` (SYNC-010 names the variable).
- Why lightweight: a rename the owner asked for in review on #393 — the unit was always MiB (`* 1024 * 1024`), only the spelling said MB. No behaviour, no default, no new constant.
- Risk check: the variable is introduced by this PR and is not in any released config, so no compatibility alias is needed; `cargo fmt --check`, `cargo clippy --tests -D warnings`, the `config::` unit tests and `scripts/check-spec-links.sh` are clean on the branch.
- Follow-up: the `*_KB` test constants are renamed to `*_KIB` in `2026-11-12-memory-budget-kib-constants.md`, per the same review thread.
