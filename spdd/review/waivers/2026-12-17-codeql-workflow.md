## 2026-12-17 — ci: add CodeQL code scanning workflow

- Scope: `.github/workflows/codeql.yml`
- Why lightweight: new CI workflow enabling GitHub code scanning (CodeQL) for the public repository; scans JavaScript/TypeScript sources and GitHub Actions workflows. No product code, spec or API touched.
- Risk check: CodeQL action @v4 is GitHub's current major; `javascript-typescript` and `actions` both run with `build-mode: none` (no build needed). Permissions are job-scoped to `security-events: write` plus read-only access to contents/actions/packages. Docs-only paths are ignored like the other workflows; the weekly schedule keeps a fresh baseline.
- Follow-up: none.
