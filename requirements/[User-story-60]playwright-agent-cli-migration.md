# User Story 60: Playwright Agent CLI Migration (MCP → CLI)

## Status

- State: Implemented
- Readiness: Migrated `@playwright/mcp` → `@playwright/cli` 0.1.22 (package.json + lockfile), removed MCP entries from `.vscode/mcp.json` and `opencode.jsonc`, deleted `scripts/playwright-mcp-devcontainer.sh`, updated `post-create.sh` + devcontainer README/json, `.gitignore`/`.dockerignore` now ignore `.playwright-cli/`. `playwright-cli --version` → 0.1.22. Browser smoke test + `pnpm test:e2e:quick` deferred to devcontainer/CI (no browser in the agent container; `@playwright/test` untouched).
- Priority: Medium — token-efficiency win for coding agents; current MCP works but is heavier.
- Related stories:
  - User Story 2 — Dependency Upgrade Program and Verification.
  - User Story 29 — Pre-Commit Tooling Evaluation (tooling-swap precedent).

## Story

As a maintainer of kinhive,
I want to replace the Playwright MCP server with the Playwright Agent CLI for agent-driven browser control,
so that coding agents (opencode / Claude Code) drive the browser at lower token cost with a purpose-built tool instead of loading MCP tool schemas and snapshots into context.

## Problem

The repo ships `@playwright/mcp` as an MCP server for agent browser control, configured in `.vscode/mcp.json` (`npx @playwright/mcp --browser chrome --headless --no-sandbox --isolated`) and `opencode.jsonc`, plus a devcontainer wrapper (`scripts/playwright-mcp-devcontainer.sh`).

Playwright's own docs position the two tools differently:

- MCP — "specialized agentic loops, exploratory automation"; higher token cost (tool schemas + snapshots in context), headed default.
- Agent CLI (`@playwright/cli`, binary `playwright-cli`) — "coding agents working with large codebases"; token-efficient output, skill-based, daemon architecture, ref-based accessibility snapshots, headless default.

kinhive is a large codebase driven by coding agents, which matches the Agent CLI's target use case.

## Desired Outcome

- `@playwright/mcp` removed from `package.json`; `@playwright/cli` added as a devDependency.
- No `playwright` MCP server entry remains in `.vscode/mcp.json` or `opencode.jsonc`.
- Agents invoke `playwright-cli` via shell; opencode/VS Code permission allowlists updated.
- `@playwright/test` (E2E) untouched and still green.

## Migration Plan

1. `package.json` — replace `"@playwright/mcp": "0.0.75"` with `"@playwright/cli": "^0.1.22"`.
2. `.vscode/mcp.json` — remove the `playwright` server entry.
3. `opencode.jsonc` — remove the playwright MCP entry; add `playwright-cli *` to shell permissions (allowlist).
4. `scripts/playwright-mcp-devcontainer.sh` — rewrite to `playwright-cli`, or delete if the headed-mode fallback is no longer needed.
5. `.devcontainer/post-create.sh` — replace `pnpm exec playwright-mcp --version` with `playwright-cli --version`.
6. `.devcontainer/README.md` — update the "Playwright MCP" section.
7. `.gitignore` / `.dockerignore` — add the `.playwright-cli` state/snapshot dir if needed.

## Verification

- [ ] `playwright-cli --version` resolves.
- [ ] `playwright-cli open <url>` + `snapshot` + `screenshot` work headless in the devcontainer.
- [ ] `pnpm test:e2e:quick` passes (uses `@playwright/test`, unaffected).
- [ ] `grep -ri playwright-mcp` outside `node_modules`/lockfile returns nothing.

## Risks

- **Invocation-model change.** MCP = structured tool calls; CLI = shell commands. Agents need `playwright-cli` on PATH plus a shell permission entry; without it, agent browser control silently stops.
- **State dir.** `.playwright-cli` snapshots/state must be gitignored (and optionally volume-persisted in the devcontainer).
- **Version pinning.** `@playwright/cli` is pre-1.0 (`0.1.22`); keep it in lockstep with `@playwright/test` releases where the docs recommend.

## Out of Scope

- `@playwright/test` E2E framework and `playwright.config.ts`.
- Bumping `@playwright/mcp` — it is being removed, not upgraded.

## Acceptance Criteria

- [ ] `@playwright/mcp` absent from `package.json`; `@playwright/cli` present.
- [ ] No playwright MCP entry in `.vscode/mcp.json` or `opencode.jsonc`.
- [ ] `playwright-cli` smoke-tested (open/snapshot/screenshot).
- [ ] `pnpm test:e2e:quick` green.
- [ ] Standard SPDD lightweight waiver (tooling change) — no full canvas required.
