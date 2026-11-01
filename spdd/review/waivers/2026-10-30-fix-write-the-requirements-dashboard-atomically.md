## 2026-10-30 — fix: write the requirements dashboard atomically

- Scope: scripts/generate-requirements-dashboard.sh
- Why lightweight: Bugfix for a reproducible corruption: two concurrent generator runs (pre-commit hook + a manual run) interleave the truncate-then-append writes and duplicate whole sections of requirements/README.md (a second Story Index table and footer line — seen on PR #93, PR #95 and previously on PR #73). The script now builds the dashboard in a per-process temp file and renames it into place.
- Risk check: Single-run output is byte-identical to the previous script (verified modulo the timestamp line); only the write path changes. A concurrency stress test (8 pairs of parallel runs) produces a clean file every time, where the previous script corrupted it on the first pair. No runtime code changes.
- Follow-up: none.
