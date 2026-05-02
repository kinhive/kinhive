# Ripple Migration: 0.3.3 → 0.3.42 (TSRX)

## Summary

Migrate from `ripple@0.3.3` + `vite-plugin-ripple@0.2.152` (`.ripple` extension, `@` reactive syntax) to `ripple@0.3.42` + `@ripple-ts/vite-plugin@0.3.42` (`.tsrx` extension, `&[]` lazy destructuring syntax).

**Scope:** 23 files (1,594 lines), ~228 `@` reactive usages, ~51 lowercase event handlers, ~104 `{'text'}` patterns.

## What Changes

| Before (0.3.3)                                | After (0.3.42)                                    |
| --------------------------------------------- | ------------------------------------------------- |
| `.ripple` extension                           | `.tsrx` extension                                 |
| `@variable` to read tracked                   | `variable` (after `let &[variable] = track(...)`) |
| `@variable = value` to write                  | `variable = value` (direct assignment)            |
| `let x = track<T>(v)`                         | `let &[x] = track<T>(v)`                          |
| `const { x } = hook()` → use `@x`             | `const &{ x } = hook()` (lazy destructure)        |
| `onclick`, `onkeydown` (lowercase)            | `onClick`, `onKeyDown` (React-style)              |
| `{'static text'}`                             | `"static text"` (double-quoted direct child)      |
| `import { ripple } from "vite-plugin-ripple"` | `import ripple from "@ripple-ts/vite-plugin"`     |
| `vite-plugin-ripple` dep                      | `@ripple-ts/vite-plugin` dep                      |
| No formatter/linter for `.ripple`             | `@tsrx/prettier-plugin` + `@tsrx/eslint-plugin`   |
| No VSCode support                             | `Ripple-TS.ripple-ts-vscode-plugin` extension     |
| No language server                            | Built-in via vscode extension                     |
| `declare module "*.ripple"`                   | Remove (TS plugin handles `.tsrx`)                |

## Phase 0: Pre-migration prep

- [ ] Create a dedicated branch: `feat/ripple-0.3.42-migration`
- [ ] Snapshot current E2E test pass (ensure green baseline)
- [ ] Document any existing workarounds to remove post-migration

## Phase 1: Update packages

- [ ] Remove `ripple@0.3.3` and `vite-plugin-ripple@0.2.152` from `packages/web`
- [ ] Add `ripple@0.3.42` and `@ripple-ts/vite-plugin@0.3.42` to `packages/web`
- [ ] Add `@tsrx/prettier-plugin@0.3.42` as root devDep
- [ ] Add `@tsrx/eslint-plugin@0.3.42` + `@tsrx/eslint-parser@0.3.42` as root devDep
- [ ] Update `vite.config.mts`: `import ripple from "@ripple-ts/vite-plugin"` (default import)
- [ ] Verify `pnpm install` succeeds

## Phase 2: Rename files `.ripple` → `.tsrx`

- [ ] Rename all 23 `.ripple` files to `.tsrx`
- [ ] Update `main.mts`: `import { App } from "./App.tsrx"`
- [ ] Update all inter-component imports (`.ripple` → `.tsrx` in import paths)
- [ ] Remove `src/ripple.d.ts` (no longer needed — TS plugin handles `.tsrx`)
- [ ] Update `tsconfig.json` if it references `.ripple`

## Phase 3: Migrate reactive syntax (per-file)

For each file, apply these mechanical transforms:

### 3a: Hooks (6 files)

- [ ] `useActivity.tsrx` — convert `track()` to `let &[x] = track()`, remove `@` reads/writes
- [ ] `useMounts.tsrx` — same
- [ ] `useNodeInfo.tsrx` — same
- [ ] `usePeers.tsrx` — same
- [ ] `useShares.tsrx` — same
- [ ] `useTickets.tsrx` — same

**Pattern for hooks:**

```
// Before:
const mounts = track<MountInfo[]>([]);
@mounts = data;
return { mounts, mountsLoading, mountsError };

// After:
let &[mounts, mountsTracked] = track<MountInfo[]>([]);
mounts = data;
return { mounts: mountsTracked, mountsLoading: mountsLoadingTracked, mountsError: mountsErrorTracked };
```

### 3b: Components consuming hooks (17 files)

- [ ] `App.tsrx` — lazy destructure hook results with `&{}`
- [ ] `OverviewTab.tsrx`
- [ ] `TicketsTab.tsrx`
- [ ] `PeersTab.tsrx`
- [ ] `MountsTab.tsrx`
- [ ] `ActivityStream.tsrx`
- [ ] `CommandPalette.tsrx`
- [ ] `ShareList.tsrx`
- [ ] `ShareDetails.tsrx`
- [ ] `ShareCard.tsrx`
- [ ] `ShareSyncStatus.tsrx`
- [ ] `SharePeerList.tsrx`
- [ ] `CreateShareForm.tsrx`
- [ ] `JoinShareForm.tsrx`
- [ ] `IssueTicketForm.tsrx`
- [ ] `MountQuickSelect.tsrx`
- [ ] `ErrorDisplay.tsrx`

**Pattern for components:**

```
// Before:
export component MountsTab(mounts: MountInfo[], mountsLoading: boolean) {
  if (mountsLoading) { ... }
}

// After:
export component MountsTab(&{ mounts, mountsLoading }: { mounts: MountInfo[], mountsLoading: boolean }) {
  if (mounts Loading) { ... }
}
```

## Phase 4: Migrate event handlers

- [ ] `onclick` → `onClick` (all files)
- [ ] `onkeydown` → `onKeyDown`
- [ ] `onchange` → `onChange`
- [ ] `oninput` → `onInput`
- [ ] `onsubmit` → `onSubmit`

## Phase 5: Migrate text content

- [ ] Replace `{'static text'}` → `"static text"` (double-quoted direct child)
- [ ] Keep `{dynamicExpression}` as-is (no change needed)
- [ ] Verify no unquoted raw text remains

## Phase 6: Update tooling configs

- [ ] Create `.prettierrc.json` with `{ "plugins": ["@tsrx/prettier-plugin"] }`
- [ ] Update `biome.json`: change `!**/*.ripple` → `!**/*.tsrx` (or remove exclusion if Prettier handles it)
- [ ] Update `lint-staged` pattern to include `.tsrx` if desired
- [ ] Update `scripts/format-changes.sh` to include `.tsrx` in frontend patterns
- [ ] Add `@tsrx/eslint-plugin` to eslint config (or biome handles linting, prettier handles formatting)
- [ ] Add `.vscode/extensions.json` recommendation for `Ripple-TS.ripple-ts-vscode-plugin`

## Phase 7: Update documentation & agent instructions

- [ ] Update `.github/instructions/web.instructions.md` (`.ripple` → `.tsrx`, `@` → `&[]`)
- [ ] Update `.github/instructions/agent-formatting.md` (remove "manual formatting" for Ripple)
- [ ] Update `.github/copilot-instructions.md` (Ripple convention section)
- [ ] Update `docs/07-testing-strategy.md` (file extensions)
- [ ] Remove `todos/component-level-frontend-tests.md` Phase 2 blocker note
- [ ] Consider adding `@tsrx/mcp` to `.vscode/mcp.json` for AI-assisted Ripple dev

## Phase 8: Verification

- [ ] `pnpm --filter web build` passes
- [ ] `pnpm test:frontend` passes
- [ ] `pnpm test:e2e` passes
- [ ] `pnpm exec prettier --check packages/web/src/**/*.tsrx` passes
- [ ] E2E behavior identical to pre-migration baseline

## Risks & Mitigations

| Risk                                     | Mitigation                                                                            |
| ---------------------------------------- | ------------------------------------------------------------------------------------- |
| Hook return type changes break consumers | Hooks return `Tracked<T>` objects; lazy `&{}` destructuring in consumers handles this |
| Prettier plugin crashes on valid code    | Pin `@tsrx/prettier-plugin@0.3.42`, test incrementally                                |
| ESLint plugin incompatible with Biome    | Keep Biome for `.ts` files, use Prettier+ESLint only for `.tsrx`                      |
| Component prop patterns differ           | Props now use lazy destructuring `&{ prop }` — systematic transform                   |
| `for` loop syntax changes                | Verify `for (const x of items; key x.id)` still works (it does per docs)              |
| Text content migration misses edge cases | Grep for remaining `{'` after migration                                               |

## Automation Opportunity

The transforms are mostly mechanical regex replacements:

1. `@(\w+)` → `$1` (remove `@` prefix for reads)
2. `@(\w+)\s*=` → `$1 =` (remove `@` for writes)
3. `let (\w+) = track` → `let &[$1] = track`
4. `const (\w+) = track` → `let &[$1] = track`
5. `onclick=` → `onClick=` (and other events)
6. `\{'([^']+)'\}` → `"$1"` (static text)
7. File rename: `*.ripple` → `*.tsrx`

A sed/codemod script can handle ~80% of the migration. The remaining 20% is hook return types and component prop destructuring patterns.

## Estimated Effort

- Phase 0-1: ~30 min (package swap, config)
- Phase 2: ~15 min (rename + imports)
- Phase 3: ~2-3 hours (syntax migration, 23 files)
- Phase 4-5: ~30 min (mechanical regex)
- Phase 6-7: ~45 min (config/docs updates)
- Phase 8: ~30 min (verification)
- **Total: ~4-5 hours of focused work**
