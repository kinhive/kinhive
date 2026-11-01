## 2026-10-28 — fix: regenerate requirements/README.md after bad merge (PR #73)

- Scope: requirements/README.md
- Why lightweight: Generated-file fix requested in PR #73 review — the dashboard had a bad merge (duplicated done-story rows for 1-12 in the active index and two conflicting footer lines). Resolved by rerunning `scripts/generate-requirements-dashboard.sh`; no manual edits. No runtime code changes.
- Risk check: Zero runtime impact. Pure documentation; diff is exactly the 12 spurious rows and the stale footer removed.
- Follow-up: none.
