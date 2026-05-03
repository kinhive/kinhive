# User Story 2: Dependency Upgrade Program and Verification

## Status

- State: Proposed
- Readiness: Ready to start
- Priority: Medium

## Story

As a maintainer,
I want a phased dependency-upgrade workflow,
so that security and compatibility improvements land safely with repeatable verification.

## Scope

- Workspace Node dependencies (`pnpm`)
- Backend Rust crates (`cargo update` lockfile refresh)
- Optional major migrations (`vitest` v4, `@types/node` v25)

## Acceptance Criteria

- [ ] Safe patch/minor updates applied and verified.
- [ ] Major upgrade candidates are tracked with explicit go/no-go criteria.
- [ ] Verification checklist is green after each phase.
- [ ] Upgrade decisions and risks are documented.

## Delivery Phases

### Phase 1: Safe Updates (Patch/Minor)

- [ ] Run workspace package updates within semver ranges.
- [ ] Run cargo lockfile updates for backend.
- [ ] Verify:
  - `pnpm build`
  - `pnpm test:frontend`
  - `pnpm test:e2e:backend`
  - `cargo clippy --manifest-path packages/backend/Cargo.toml -- -D warnings`
  - `cargo test --manifest-path packages/backend/Cargo.toml`

### Phase 2: `vitest` v4 Migration Decision

- [ ] Prototype upgrade branch for `vitest` v4.
- [ ] Resolve config/runtime changes.
- [ ] Approve or defer with rationale.

### Phase 3: Node Types Alignment

- [ ] Align `@types/node` major only when runtime upgrade plan exists.

### Phase 4: Tailwind Syntax Modernization

- [ ] Migrate shorthand syntax in scoped, testable batches.

## Out of Scope

- Runtime Node major upgrade itself.

## Related Artifacts

- `package.json`
- `packages/backend/Cargo.toml`
