## 2026-10-30 — fix: drop the duplicated dashboard footer in requirements/README.md (PR #95)

- Scope: requirements/README.md
- Why lightweight: The toolchain PR's dashboard regeneration appended a second footer line instead of replacing the previous one (two concurrent generator runs interleaved their non-atomic writes; reproduced locally). This reruns `scripts/generate-requirements-dashboard.sh` against a clean file. No manual edits, no runtime code changes.
- Risk check: Zero runtime impact. Pure generated documentation; the diff removes exactly the stale duplicate footer.
- Follow-up: the generator's non-atomic write is fixed in the `fix/dashboard-generator-atomic-write` branch.
