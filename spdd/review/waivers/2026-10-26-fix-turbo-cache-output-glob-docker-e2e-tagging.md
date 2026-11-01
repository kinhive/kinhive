## 2026-10-26 — fix: turbo cache output glob + @docker e2e tagging

- Scope: turbo.json, package.json, tests/e2e/test_search_ui.compose.spec.ts
- Why lightweight: Build-config fix (turbo `outputs` now caches `public/dist/**` where vite actually writes) + test tagging (docker-stack e2e tagged `@docker`, skipped by default via `--grep-invert @docker`). No runtime behavior change.
- Risk check: tagging verified via `playwright --list` (default = 0 compose tests, `@docker` = 2); turbo output glob matches `vite.config` `outDir: public/dist`.
- Follow-up: confirm a turbo cache-hit restores the bundle (background build).
