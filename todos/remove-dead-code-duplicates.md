# Remove Dead Code and Duplicate Files

## Context
- Several files are confirmed dead code or near-identical duplicates.
- Legacy `watcher.rs` (170 lines) coexists with the superseding `fs/watcher.rs` (804 lines), violating the established `fs/` module boundary.
- Multiple duplicate config and test files exist in `packages/web/`.

## Phase 1: Backend dead code
- [ ] Confirm `watcher.rs` (root-level, 170 lines) is unused — grep for imports/references
- [ ] Remove `packages/backend/src/watcher.rs` if confirmed dead
- [ ] Remove its `pub mod watcher` declaration from `lib.rs` if present
- [ ] Verify `cargo build` and all tests pass

## Phase 2: Frontend duplicate configs
- [ ] Remove `packages/web/vite.config.ts` (duplicate of `vite.config.mts` — only `.mts` is used)
- [ ] Remove `packages/web/vitest.config.ts` (duplicate of `vitest.config.mts` — scripts use `.mts`)
- [ ] Remove `packages/web/src/server.test.ts` (duplicate of `server.test.mts`)
- [ ] Verify all build/test scripts still resolve the `.mts` variants

## Phase 3: Frontend dead components
- [ ] Confirm `Header.ripple` (121 lines) is unused — header is inlined in `App.ripple`
- [ ] Remove `packages/web/src/client/components/Header.ripple` if confirmed dead
- [ ] Remove duplicate `resolveMountForPath()` from `App.ripple` (lines 36-48) — `mountUtils.ts` version is the canonical one
- [ ] Remove duplicate `isPathReadOnly()` from `mountCache.ts` — keep in `mountUtils.ts` only

## Acceptance Criteria
- [ ] No dead `.ts`/`.mts` duplicate configs remain
- [ ] Legacy `watcher.rs` removed
- [ ] Unused `Header.ripple` removed
- [ ] All tests pass (backend + frontend + E2E)
