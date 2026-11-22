# User Story 20: Comprehensive Prettier Enforcement Across All Tools

## Status

- State: Done
- Readiness: Phase 1 implemented; Phase 2 resolved (pre-commit lint-staged deemed sufficient)
- Priority: High (CI keeps failing on unformatted markdown)

## Problem

CI runs `prettier --check .` (all files), but enforcement hooks only cover a subset:

- **lint-staged**: Only formatted `*.{js,jsx,ts,tsx,mjs,mts,cjs,cts,json,css,tsrx}` — **no `.md` files**
- **opencode posttooluse hook** (`format-changes.sh`): Only checked `packages/web/src/` and `packages/backend/` — **missed root-level `.md`, `spdd/`, `requirements/`, `.github/`**
- **GitHub Copilot**: No post-edit formatting hook at all — relies entirely on lint-staged at commit time

This means markdown formatting issues introduced by AI agents (both opencode and Copilot) pass the pre-commit hook but fail CI.

## Story

As a developer using multiple AI coding tools, I want all formatting to be enforced consistently regardless of which tool I use, so that CI never fails on formatting issues that should have been caught locally.

## Root Cause Analysis

```mermaid
graph TD
    A[Agent edits .md file] --> B{Which tool?}
    B -->|opencode| C[posttooluse hook fires]
    C --> D[format-changes.sh --changed-only]
    D --> E{Has .md changes?}
    E -->|Before fix: NO match| F[Skip formatting]
    E -->|After fix: YES| G[Run prettier on .md]
    B -->|Copilot| H[No post-edit hook]
    H --> I[Commit triggers lint-staged]
    I --> J{.md in glob?}
    J -->|Before fix: NO| K[Skip formatting]
    J -->|After fix: YES| L[Run prettier on .md]
    F --> M[CI fails: prettier --check .]
    K --> M
    G --> N[CI passes]
    L --> N
```

## Phases

### Phase 1: Immediate fixes (implemented)

- [x] Added `*.md` to lint-staged config in `package.json`
- [x] Added markdown detection and formatting to `format-changes.sh`
- [x] Updated `agent-formatting.md` to include `.md` in formatting table and broaden `applyTo` pattern
- [x] Fixed `generate-requirements-dashboard.sh` to not mark "Proposed" stories as ✅
- [x] Formatted the 4 files that caused CI failure

### Phase 2: Copilot post-edit formatting hook (proposed)

The opencode posttooluse hook (`scripts/hooks/posttooluse-format-gate.sh`) auto-formats after every file edit. GitHub Copilot has no equivalent built-in hook.

Options to close the gap:

1. **VS Code format-on-save** — Already enabled (`editor.formatOnSave: true`), but only works when the user saves a file manually, not when Copilot edits files via agent mode.
2. **Copilot agent instruction** — Add explicit instruction to run `pnpm exec prettier --write <file>` after editing `.md` files. Unreliable (agents forget).
3. **Pre-commit is sufficient** — With `.md` now in lint-staged, all markdown gets formatted at commit time. This is the pragmatic solution since both tools commit through git.

**Recommendation**: Phase 1 (lint-staged) is sufficient. The pre-commit hook is the reliable enforcement point. The opencode posttooluse hook is a nice-to-have optimization but not a correctness requirement.

## Acceptance Criteria

- [x] `*.md` files included in lint-staged prettier formatting
- [x] `format-changes.sh` detects and formats changed markdown files
- [x] `agent-formatting.md` documents markdown formatting requirements
- [x] Dashboard script correctly badges "Proposed" stories as 📋 not ✅
- [x] CI passes on next push (formatting issues resolved)
- [x] Phase 2 decision documented (pre-commit deemed sufficient — see Phase 2 section above)

## Scope Out

- Adding YAML formatting to prettier (not currently checked by CI)
- Copilot-specific post-edit hooks (no API for this)
- Prettier for TOML or other non-code files

## Archive

- archived: 2026-10-28
