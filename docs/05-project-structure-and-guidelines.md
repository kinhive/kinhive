# 05. Project Structure and Guidelines

This document describes the repository structure, working conventions, and project-level goals/non-goals.

## Repository Structure

```
kinhive/
├── docs/                          # Architecture notes, worklogs, project guidance
├── packages/
│   ├── backend/                   # Rust backend (Iroh + axum)
│   │   ├── src/
│   │   │   ├── sync/              # Read-sync lifecycle and progress tracking
│   │   │   ├── fs/                # Filesystem watcher and fs-specific logic
│   │   │   ├── store/mirror_state/ # SQLite persistence for mirror entries/conflicts
│   │   │   ├── reconciler/        # Sort-merge reconciliation planning
│   │   │   ├── app_state.rs       # Shared state and shutdown handles
│   │   │   ├── routes.rs          # HTTP route table and OpenAPI document
│   │   │   ├── startup.rs         # Node identity, endpoint and app factory
│   │   │   └── lib.rs             # Module composition and public re-exports
│   │   └── tests/                 # Integration tests
│   └── web/                       # Frontend app and server proxy
├── tests/
│   └── e2e/                       # Playwright E2E specs and helpers
└── README.md
```

## Working Conventions

### 1. Backlog and planning

- Track actionable work as story cards in GitHub issues (label `type:story`); the `Projects` board is the backlog view.
- Track research and postponed analysis in [spdd/analysis/](../spdd/analysis/).
- Feature-level design contracts live in [spdd/prompt/](../spdd/prompt/).
- Use markdown checklists (`- [ ]`) and keep progress updated during implementation.
- For multi-step work, organize tasks into explicit phases.
- See [docs/spdd-workflow-reference.md](spdd-workflow-reference.md) for naming, lifecycle, and review conventions.

### 2. Docs placement

- Put durable architecture/process documentation in [docs](./).
- Use numbered filenames for major docs to keep order:
  - `01-...md`, `02-...md`, etc.
- Keep project-wide policy/process docs in this folder, not inside feature code.

### 3. Backend module boundaries

- Keep I/O and orchestration concerns separated where practical:
  - `sync/` for read-sync lifecycle/progress
  - `fs/` for watcher and filesystem concerns
  - `reconciler` for diff/planning logic
  - `mirror_state` for persistence schema and access
- Avoid large multi-purpose modules when adding new functionality.

### 4. Test strategy

- Prefer integration tests for end-to-end behavior.
- Add targeted unit tests when logic has many branches or failure paths.
- For filesystem-heavy logic:
  - Keep real FS integration tests
  - Add tempfs-backed tests (`tempfile::TempDir`) for deterministic behavior with real FS semantics.

## Project Goals

1. Reliable private P2P sharing with ticket-based access.
2. Resumable, uncertainty-tolerant synchronization.
3. Clear conflict handling instead of silent data loss.
4. Good UX feedback with progress and understandable sync phases.
5. Maintainable architecture with explicit module boundaries.

## Non-Goals (for now)

1. Full Dropbox-like real-time collaboration semantics.
2. Global conflict auto-resolution for all edge cases.
3. Cross-device remote administration UI.
4. Multi-tenant cloud-hosted orchestration service.
5. Replacing robust integration tests with only unit tests.

## Definition of Done for New Backend Features

1. Behavior implemented with tests.
2. No regression in existing backend test suite.
3. Relevant docs updated:
   - [README.md](../README.md)
   - [packages/backend/README.md](../packages/backend/README.md)
   - this docs folder, if architecture/process changed
4. New actionable follow-ups captured as story-card issues or analysis in [spdd/analysis/](../spdd/analysis/) when not completed in current change.

## Maintenance Notes

- Revisit this document whenever module boundaries or workflow conventions evolve.
- Keep goals/non-goals concise and stable; avoid adding implementation details here.

## Theme System

The frontend supports light and dark mode using CSS custom properties (tokens) defined in `packages/web/src/client/tailwind.css`.

### Architecture

- **Tokens**: Semantic color variables (`--color-surface`, `--color-text`, `--color-border`, `--color-accent`, etc.) defined under `:root` (light) and `[data-theme="dark"]`.
- **Toggle state**: Stored in `localStorage` key `theme`. Values: `"light"`, `"dark"`, or absent (falls back to `prefers-color-scheme`, then light).
- **Application**: `ThemeToggle` (`packages/web/src/client/components/ThemeToggle.tsrx`) applies the theme by setting the `data-theme` attribute on `<html>` when it mounts.
- **Components**: All components use tokenized Tailwind classes (`bg-(--color-surface)`, `text-(--color-text)`, etc.) — no hardcoded colors.

### Adding New Colors

1. Add the variable to both `:root` and `[data-theme="dark"]` blocks in `tailwind.css`.
2. Use `var(--color-your-token)` in component styles.
3. Maintain accessible contrast ratios (WCAG AA minimum).

### Testing

- Unit tests in `packages/web/src/client/utils/__tests__/theme.test.mts` cover stored-value handling for the theme preference.
