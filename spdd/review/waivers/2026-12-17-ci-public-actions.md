## 2026-12-17 — ci: run full CI on main pushes and attest published images

- Scope: `.github/workflows/ci.yml`
- Why lightweight: CI workflow change for the newly public repository (standard GitHub-hosted runners are free on public repos) — adds a `push` trigger for `main` and provenance attestations for the published images. No product code, spec or API touched.
- Risk check: the existing job conditions already key on `github.event_name != 'pull_request'`, so `push` follows the same `changes` classifier path as `workflow_dispatch`. Attestations run only on the default branch after the build-push steps and reuse their digest outputs; `attestations: write` and `id-token: write` are scoped to `heavy-suite`.
- Follow-up: pause the Hermes 3h batch dispatcher cron after merge.
