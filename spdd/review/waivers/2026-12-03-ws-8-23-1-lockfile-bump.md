## 2026-12-03 — fix(deps): bump ws 8.22.1 → 8.23.1 (Dependabot #113)

- Scope: `pnpm-lock.yaml` (ws 8.22.1 resolved as 8.23.1; no manifest or `pnpm.overrides` change).
- Why lightweight: dependency-only lockfile bump for Dependabot alert #113 (GHSA-37g9-w4hg-h9qr, high; vulnerable range `>= 8.0.0 < 8.23.0`). `pnpm update --lockfile-only ws` reaches 8.23.1 inside the existing ranges (`happy-dom@21.0.4` → `^8.21.0`, `storybook@10.6.3` → `^8.21.1`), so no source or API change is involved.
- Risk check: `ws` is a dev-only transitive dependency (happy-dom and storybook, both devDependencies of `@kinhive/web`); `pnpm why --prod ws` is empty and `pnpm deploy --prod` ships no `ws`. `pnpm why ws` resolves a single version, 8.23.1, and the lockfile diff is 5 lines changed in `pnpm-lock.yaml` only.
- Follow-up: none; alert #113 closes once the lockfile reaches `main`.
