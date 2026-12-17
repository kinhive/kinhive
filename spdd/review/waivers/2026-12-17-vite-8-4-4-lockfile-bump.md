## 2026-12-17 — fix(deps): bump vite 8.3.5 → 8.4.4 (Dependabot #115)

- Scope: `pnpm-lock.yaml` only — `vite` (`^8.3.7`, after PR #67 on main) resolves to `8.4.4` along with its `rolldown` `1.5.1` transitive graph and peer-suffix updates; no `package.json` change and no new `pnpm.overrides` entry.
- Why lightweight: dependency-only lockfile bump for Dependabot alert #115 (critical; vulnerable range `>= 8.3.0, < 8.3.7`, first patched `8.3.7`). `8.4.4` is inside the existing `^8.3.7` range, so `pnpm update --lockfile-only vite` resolves it without touching the manifest; no source or API change is involved.
- Risk check: `vite` is dev-only here — `pnpm why vite` resolves a single `8.4.4` through root devDependencies (`@kinhive/web`) and `@storybook/*-vite` / `vitest`, and `pnpm why --prod vite` is empty; the dev server is not network-exposed. `vite@8.3.5` no longer appears in `pnpm-lock.yaml`, `git diff --stat` touches only `pnpm-lock.yaml`, and `pnpm install --frozen-lockfile` succeeds.
- Follow-up: none; alert #115 closes once the lockfile reaches `main`.
