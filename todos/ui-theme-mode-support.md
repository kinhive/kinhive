# UI Theme Mode Support

## Context
- Parts of the current UI render with mixed light/dark assumptions.
- The app should support both light mode and dark mode consistently.

## Phase 1: Theme Foundation
- [ ] Define semantic color tokens (surface, text, border, accent, danger, success) in [packages/web/src/client/tailwind.css](packages/web/src/client/tailwind.css) using CSS variables.
- [ ] Add theme selectors for light/dark (`:root` and `[data-theme="dark"]`) and keep contrast accessible.
- [ ] Add a single app-level theme switch state and persist it (localStorage).

## Phase 2: Component Coverage
- [ ] Migrate shared primitives (`panel`, `field-input`, `action-*`, `ticket-row`, `activity-item`, `nav-item`) to semantic tokens.
- [ ] Audit all hard-coded colors in Ripple components under `packages/web/src/client/components` and replace with tokenized classes/styles.
- [ ] Verify modal overlays, borders, and focus states in both themes.

## Phase 3: Validation
- [ ] Add frontend tests for theme toggle persistence and class/state application.
- [ ] Run visual/manual checks across desktop and mobile breakpoints for light and dark.
- [ ] Update docs with theme behavior and implementation notes.

## Acceptance Criteria
- [ ] User can switch between light and dark mode without mixed-theme elements.
- [ ] All key screens (overview, shares, tickets, peers, mounts, modals) are legible and stylistically consistent in both modes.
- [ ] Automated checks and tests pass after the theme changes.
