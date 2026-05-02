# Storybook-like Component Preview for Ripple/TSRX

## Context

We want a visual component development environment to preview and interact with
our `.tsrx` components in isolation. Since Ripple uses `.tsrx` files, we need to
evaluate which tools can compile and render them.

## Key Discovery: TSRX Cross-Compilation

TSRX is a standalone language that compiles to multiple target runtimes:

- **Ripple** (native) via `@ripple-ts/vite-plugin` (v0.3.42)
- **React** via `@tsrx/vite-plugin-react` (v0.0.24)
- **Solid** via `@tsrx/vite-plugin-solid` (v0.0.22)
- **Vue** via `@tsrx/vite-plugin-vue` (v0.0.8)

This means Storybook's React integration can potentially consume `.tsrx` files
directly — no framework lock-in concerns.

## Options Comparison

### Option A: Storybook + React TSRX Plugin

**How**: Use `@storybook/react-vite` + `@tsrx/vite-plugin-react` to compile
`.tsrx` components to React, which Storybook renders natively.

| Aspect              | Details                                                                                                          |
| ------------------- | ---------------------------------------------------------------------------------------------------------------- |
| Maturity            | Storybook 10.3.x — mature, widely adopted                                                                        |
| TSRX Support        | Via `@tsrx/vite-plugin-react` (v0.0.24, early)                                                                   |
| Reactivity Fidelity | Components re-compiled as React — `track()` becomes React hooks. Behavior may differ subtly from Ripple runtime. |
| Setup Complexity    | Medium — add storybook, react, react-dom, @tsrx/vite-plugin-react, configure Vite plugin swap                    |
| Addon Ecosystem     | Huge — controls, actions, docs, a11y, visual testing                                                             |
| Risk                | TSRX→React compiler is v0.0.24 (early); edge-case rendering differences possible                                 |

```bash
# Rough setup
pnpm add -D @storybook/react-vite @tsrx/vite-plugin-react react react-dom
npx storybook@latest init --type react --builder vite
# Then configure .storybook/main.ts to use @tsrx/vite-plugin-react
```

### Option B: Custom Vite Dev Playground (Native Ripple)

**How**: Create a standalone Vite app using `@ripple-ts/vite-plugin` that
imports each component and renders them with mock props.

| Aspect              | Details                                                    |
| ------------------- | ---------------------------------------------------------- |
| Maturity            | Custom solution — minimal framework                        |
| TSRX Support        | Native Ripple runtime — zero fidelity concerns             |
| Reactivity Fidelity | Perfect — same runtime as production                       |
| Setup Complexity    | Low — just a Vite app with a component gallery page        |
| Addon Ecosystem     | None — you build what you need                             |
| Risk                | Low — but no built-in controls, docs, or visual regression |

```bash
# Rough setup
mkdir packages/playground
# Create a simple Vite app that imports components from ../web/src/client/
# Add navigation between component previews
```

### Option C: LiveCodes Integration

**How**: The Ripple repo has `.livecodes/` config. LiveCodes is a browser-based
code playground that supports multiple frameworks.

| Aspect              | Details                                                             |
| ------------------- | ------------------------------------------------------------------- |
| Maturity            | LiveCodes — open-source, actively maintained                        |
| TSRX Support        | Has Ripple integration (per Ripple repo's .livecodes config)        |
| Reactivity Fidelity | Uses Ripple runtime — should be accurate                            |
| Setup Complexity    | Low — browser-based, minimal config                                 |
| Addon Ecosystem     | Limited — basic code editing + preview                              |
| Risk                | Designed for single-file demos, not full component library browsing |

### Option D: Histoire (Vue Story-like, framework-agnostic)

**How**: Histoire supports Vite plugins natively and could potentially work
with the Ripple Vite plugin directly.

| Aspect              | Details                                  |
| ------------------- | ---------------------------------------- |
| Maturity            | v1.0.0-beta.1 — pre-release              |
| TSRX Support        | Unproven — would need custom integration |
| Reactivity Fidelity | Unknown                                  |
| Setup Complexity    | High — experimental integration          |
| Risk                | High — may not work at all with Ripple   |

## Recommendation

**Start with Option B (Custom Vite Playground), upgrade to Option A if needed.**

Rationale:

1. **Option B** is fastest to set up (days, not weeks) and guarantees 100%
   runtime fidelity since it uses the same Ripple runtime as production.
2. A simple gallery page with component previews + prop controls gives
   immediate value for visual development.
3. Once `@tsrx/vite-plugin-react` matures past v0.x, migrating to **Option A**
   (Storybook) becomes straightforward and adds controls/docs/testing.
4. The two approaches aren't mutually exclusive — the playground can exist
   alongside Storybook.

## Implementation Plan for Option B

### Phase 1: Minimal Playground

- [ ] Create `packages/playground/` with Vite + Ripple config
- [ ] Import all components from `../web/src/client/components/`
- [ ] Create a sidebar navigation listing each component
- [ ] Render each component with representative mock props
- [ ] Add `pnpm dev:playground` script

### Phase 2: Interactive Controls

- [ ] Add prop editors (text inputs, toggles, selects) per component
- [ ] Add theme toggle (light/dark mode preview)
- [ ] Add responsive viewport switcher

### Phase 3: Storybook Migration (when TSRX→React matures)

- [ ] Evaluate `@tsrx/vite-plugin-react` stability (target: v0.1.0+)
- [ ] Set up Storybook with React+Vite builder
- [ ] Write `.stories.tsx` files for each component
- [ ] Add visual regression testing via Storybook's test runner
