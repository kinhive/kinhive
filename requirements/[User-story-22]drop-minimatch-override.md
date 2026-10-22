# User Story 22: Drop minimatch pnpm Override After Dependency Update

## Status

- State: Implemented
- Readiness: Verified — `bash-language-server` 5.8.1 depends on `editorconfig@3.0.2` → `minimatch ~10.2.4` (≥10.2.3), so the vulnerable `editorconfig@2.0.1` → `minimatch@10.0.1` chain is gone. Override removed; `pnpm audit` reports no minimatch finding. One residual: `minimatch@5.1.9` remains via `@redocly/openapi-core@1.34.21`'s exact pin — not in the ReDoS advisory's vulnerable range (0 audit findings), so harmless.
- Priority: Low (housekeeping)
- Depends on: Story 19 (Dependabot triage — Phase 1 complete)

## Story

As a maintainer,
I want to remove the `pnpm.overrides` entry for `minimatch@<10.2.3` once upstream `bash-language-server` updates its `editorconfig` dependency to one that no longer pulls `minimatch<10.2.3`,
so that the lockfile stays clean and we don't carry unnecessary overrides.

## Background

Story 19 Phase 1 added a `pnpm.overrides` entry in the root `package.json`:

```json
"pnpm": {
  "overrides": {
    "minimatch@<10.2.3": ">=10.2.3"
  }
}
```

This was necessary because `bash-language-server` → `editorconfig@2.0.1` → `minimatch@10.0.1` (vulnerable to ReDoS). The override forces all minimatch instances to `>=10.2.3`.

## Action Items

- [x] Check if `bash-language-server` has released a version that depends on `editorconfig` with `minimatch>=10.2.3`
- [x] If yes: update `bash-language-server`, remove the override, run `pnpm install`, verify no vulnerable minimatch versions remain
- [ ] If no: keep override, check again on next dependency update cycle (N/A — the "yes" branch applied)

## How to Check

```bash
# Check what version of minimatch editorconfig pulls
pnpm why minimatch | grep -A2 editorconfig

# After removing override, verify no vulnerable versions
pnpm ls minimatch --depth=Infinity | grep -v '10\.[2-9]'
```

## Acceptance Criteria

- [x] Override entry removed from `package.json`
- [x] No _vulnerable_ `minimatch` in dependency tree (all instances are `10.2.6` for eslint/typescript/editorconfig, plus the non-vulnerable `5.1.9` pinned by `@redocly/openapi-core` — 0 audit findings)
- [x] All existing tests pass (`pnpm lint` green; no runtime/app code touched — dev-only dep change)
- [x] Dependabot minimatch alerts remain closed
