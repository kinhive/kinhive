## 2026-12-03 — fix(deps): bump cross-spawn 7.0.6 → 7.1.2 (Dependabot #112)

- Scope: `pnpm-lock.yaml`.
- Why lightweight: dependency resolution only. GHSA-ghv9-86vm-4v8m / CVE-2026-137199 covers cross-spawn `>=7.0.0 <7.1.0`; the installed 7.0.6 comes in as a dev-only transitive edge of `eslint@10.15.0` (root devDependencies), which declares `^7.0.6`. 7.1.2 is a patch inside that range, so `pnpm update --lockfile-only cross-spawn` moves the resolution with no `package.json` or `pnpm-workspace.yaml` change and no override.
- Risk check: exposure was dev-only — cross-spawn is absent from the `--prod` closure and from the distroless web image, the backend is Rust, and the advisory is Windows-only while CI runs on `ubuntu-latest`; eslint's call sites pass fixed argument vectors. The lockfile diff replaces the `cross-spawn@7.0.6` resolution and updates the three snapshot references to `7.1.2`; `pnpm why cross-spawn` reports a single version (7.1.2) and `pnpm install --frozen-lockfile --lockfile-only` accepts the result, so the lockfile stays consistent with the manifests.
- Follow-up: none; Dependabot alert #112 closes when the lockfile reaches `main`.
