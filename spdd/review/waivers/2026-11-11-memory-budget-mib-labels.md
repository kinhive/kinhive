## 2026-11-11 — test(backend): state the memory budgets in MiB

- Scope: `packages/backend/tests/memory_budget.rs` (the budget constants are written as `N * 1024` KiB instead of a decimal approximation of the same name, and every comment saying "MB" says "MiB"), `spdd/analysis/GH-390-*` and `spdd/prompt/GH-390-*` (the same wording in the measured numbers and the R6 constraint).
- Why lightweight: a review follow-up on #393 with no behaviour to design — the owner reads "MB" as MiB, so the labels now match the unit the numbers were always measured in. No production code, no new constant, no new test.
- Risk check: every budget moves up by 2.4% (256 000 → 262 144 KB) while the measured growth is two orders of magnitude below it (C4 9 128 KB and 5 288 KB, C5 1 320 KB), so the ceilings still fail on the pre-fix behaviour (567 MiB / 795 MiB). `cargo check --tests`, `cargo clippy --tests -D warnings` and `cargo fmt --check` are clean on the branch.
- Follow-up: none. The `*_KB` constant names and the `APPLY_BATCH_BYTE_BUDGET_MB` env var keep their names — `config.rs` already documents that variable as MiB.
