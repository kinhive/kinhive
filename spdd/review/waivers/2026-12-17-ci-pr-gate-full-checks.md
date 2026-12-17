## 2026-12-17 — ci: run full checks on pull requests and require them before merge

- Scope: `.github/workflows/ci.yml`
- Why lightweight: CI workflow change with free Actions minutes on the public repository — moves `quality-and-unit` onto pull requests, makes `changes` diff a pull request against its base branch, runs the classifier-gated `heavy-suite` on pull requests, adds a stable `Heavy Suite Gate` wrapper check, and drops the pull-request `paths-ignore` so required status checks always report. No product code, spec or API touched.
- Risk check: pull-request runs exercise the new paths on the PR itself (job names, classifier base, `Heavy Suite Gate`); the default branch keeps its full run on every push unchanged, and drafts still skip the jobs. The only behaviour change on the default branch is `changes` skipping drafts, which never run there.
- Follow-up: in the `protect-main` ruleset require `Lint And Format`, `Generated Artifacts In Sync`, `Quality And Unit Tests` and `Heavy Suite Gate` (owner action — the App holds no Administration permission, so it cannot edit the ruleset).
