# User Story 2: Dependency Upgrade Program and Verification

## Status

- State: Phase 1 Implemented (Phases 2–4 pending)
- Readiness: Done (Phase 1)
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

- [x] Safe patch/minor updates applied and verified.
- [ ] Major upgrade candidates are tracked with explicit go/no-go criteria.
- [x] Verification checklist is green after each phase.
- [ ] Upgrade decisions and risks are documented.

## Delivery Phases

### Phase 1: Safe Updates (Patch/Minor)

- [x] Run workspace package updates within semver ranges.
- [x] Run cargo lockfile updates for backend.
- [x] Verify:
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
