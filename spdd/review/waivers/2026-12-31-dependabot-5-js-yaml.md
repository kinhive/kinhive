## 2026-12-31 — fix(deps): bump js-yaml 4.3.2 → 4.3.3 (Dependabot #5)

- Scope: `pnpm-lock.yaml` only — `pnpm update --lockfile-only @redocly/openapi-core` moves `@redocly/openapi-core` `1.34.21` → `1.34.25` (inside `openapi-typescript@7.13.0`'s `^1.34.6` range), which pins `js-yaml` `4.3.2` → `4.3.3`; 8 insertions / 8 deletions across 5 hunks. No `package.json` change, no `pnpm.overrides` entry, no source or API change.
- Why lightweight: dependency-only lockfile bump for Dependabot alert #5 (high; vulnerable range `>= 4.0.0, < 4.3.3`, patched floor `4.3.3`). `@redocly/openapi-core@1.34.21` pins `js-yaml` exactly to `4.3.2`, so the parent bump inside the existing range is the path that reaches `4.3.3` without an override.
- Risk check: `pnpm why js-yaml` reports a single `js-yaml@4.3.3` under `@redocly/openapi-core@1.34.25` (dev-only via `openapi-typescript@7.13.0`), `pnpm why js-yaml --prod` is empty, and `4.3.2` no longer appears in `pnpm-lock.yaml`.
- Follow-up: none; alert #5 closes once the lockfile reaches `main`.
