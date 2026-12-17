## 2026-12-17 — ci: limit CI workflow token permissions

- Scope: `.github/workflows/ci.yml`
- Why lightweight: adds a workflow-level `permissions: contents: read` block so CodeQL's `actions/missing-workflow-permissions` alert on the new `Heavy Suite Gate` job clears; jobs that need write scopes already declare them at job level. No product code, spec or API touched.
- Risk check: every job keeps its previous scope or narrower — `changes` keeps `actions: read`, `heavy-suite` keeps `packages: write`/`attestations: write`/`id-token: write`, `docker-image-publish` keeps `packages: write`; the remaining jobs only read the checkout.
- Follow-up: none.
