## 2026-11-12 — test(backend): spell the memory budgets in KiB

- Scope: `packages/backend/tests/memory_budget.rs` (every `*_KB` budget constant → `*_KIB`, the `growth_kb` locals and the assertion messages), `packages/backend/tests/common/rss.rs` (`rss_kb`/`budget_kb`/`growth_limit_kb`/`read_vm_rss_kb` → `*_kib`, unit strings in the panic reports), `docs/07-testing-strategy.md` (names the `*_BUDGET_KB` / `*_GROWTH_KB` constants), `spdd/prompt/GH-390-…` (the story prompt cites two of them).
- Why lightweight: a rename the owner asked for in review on #393 — the values are `n * 1024`, so the unit was always KiB and only the spelling said KB. No value, no threshold and no assertion changes.
- Risk check: `cargo check --tests`, `cargo clippy --tests -D warnings`, `cargo fmt --check` and `scripts/check-spec-links.sh` are clean on the branch. The measured growth stays two orders of magnitude below every ceiling, so the renames cannot move a verdict.
- Follow-up: none. `/proc/self/status` reports `VmRSS` in kB, which is KiB — `read_vm_rss_kib` now says so.
