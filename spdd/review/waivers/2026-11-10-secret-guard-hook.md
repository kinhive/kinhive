## 2026-11-10: chore(hooks): wire secret-guard into pre-commit and commit-msg

- Scope: `scripts/hooks/secret-guard.sh` (new), `scripts/tests/secret-guard.test.sh` (new) and `lefthook.yml` (`secret-guard` in `pre-commit` and `secret-guard-msg` in `commit-msg`).
- Why lightweight: deterministic Git hook tooling completing Acceptance Criterion 4 of Story 75 (#190), where `chore/secret-guard-hook` had remained unmerged before the `bcab1f1` history rewrite. No application runtime, API or specification behavior changes.
- Risk check: `bash scripts/tests/secret-guard.test.sh` passes all 5 assertions (silent no-op when `SENSITIVE_PATTERNS_FILE` is absent, CRLF and `#` comment parsing, staged index blocking with `<redacted>` output, unstaged working-tree isolation, and commit-message blocking ignoring git `#` comment lines); `prettier --check` passes on `lefthook.yml` and this waiver file; `lefthook install` and commit hooks run cleanly.
- Follow-up: keep `SENSITIVE_PATTERNS_FILE` populated with the real infrastructure identifiers (never placeholders) on machines that hold private deployment configuration.
