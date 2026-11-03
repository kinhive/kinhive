## 2026-11-03 — docs(ci): report the current state of every CI performance lever

- Scope: `docs/09-ci-performance-analysis.md` (rewritten as a present-tense status
  report for the ten levers tracked by Story 40) and this waiver entry.
- Why lightweight: docs-only correction. The reference document is restated against
  the default branch's configuration files; no application source, test, workflow or
  runtime behaviour changes.
- Risk check: every claim is checked against `origin/main` (`.cargo/config.toml`, root
  `Cargo.toml`, `.config/nextest.toml`, `.github/workflows/ci.yml`,
  `packages/backend/Dockerfile`, `.vscode/settings.json`, devcontainer files) and
  carries a `file:line` reference; the unsourced timing tables are dropped rather than
  restated.
- Follow-up: items 5, 6, 8 and 10 stay deferred and wait for an owner decision on #161.
