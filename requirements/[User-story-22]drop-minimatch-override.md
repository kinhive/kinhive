# User Story 22: Drop minimatch pnpm Override After Dependency Update

## Status

- State: Proposed
- Readiness: Ready to check on next dependency update cycle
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

- [ ] Check if `bash-language-server` has released a version that depends on `editorconfig` with `minimatch>=10.2.3`
- [ ] If yes: update `bash-language-server`, remove the override, run `pnpm install`, verify no vulnerable minimatch versions remain
- [ ] If no: keep override, check again on next dependency update cycle

## How to Check

```bash
# Check what version of minimatch editorconfig pulls
pnpm why minimatch | grep -A2 editorconfig

# After removing override, verify no vulnerable versions
pnpm ls minimatch --depth=Infinity | grep -v '10\.[2-9]'
```

## Acceptance Criteria

- [ ] Override entry removed from `package.json`
- [ ] No `minimatch<10.2.3` in dependency tree
- [ ] All existing tests pass
- [ ] Dependabot minimatch alerts remain closed
