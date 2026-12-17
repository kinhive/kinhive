## 2026-12-17 — fix(devcontainer): call playwright-cli through pnpm in post-create

- Scope: `.devcontainer/post-create.sh`
- Why lightweight: root-cause fix in the devcontainer bootstrap script; no source, test or runtime behaviour change.
- Risk check: `playwright-cli` resolves only from `node_modules/.bin`, which the postCreate shell does not put on `PATH`; the bare call exited 127 and aborted the rebuild right before `post-start.sh`, after `pnpm install` had already succeeded. `pnpm exec playwright-cli --version` resolves the same `@playwright/cli` bin through the workspace install (0.1.22, exit 0). Verified on a clean `devcontainer up` rebuild.
- Follow-up: none.
