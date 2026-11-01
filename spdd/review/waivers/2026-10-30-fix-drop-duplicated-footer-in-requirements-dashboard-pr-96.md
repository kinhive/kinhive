## 2026-10-30 — fix: drop duplicated footer in requirements dashboard (PR #96)

- Scope: requirements/README.md
- Why lightweight: Generated-file fix flagged in PR #96 review — the Story 101 row was added with a second, appended footer line instead of replacing the stale one (67-active then 68-active). Resolved by rerunning `scripts/generate-requirements-dashboard.sh`; no manual edits. No runtime code changes.
- Risk check: Zero runtime impact. Pure documentation; diff is exactly the stale footer line removed.
