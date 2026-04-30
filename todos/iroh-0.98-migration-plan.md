# Iroh 0.98.x Migration Plan

## Goal
Upgrade backend networking/storage dependencies to the 0.98.x iroh family with minimal regressions and a rollback-safe path.

## Scope
- packages/backend dependency graph and compilation
- backend integration tests and API behavior stability
- OpenAPI generation workflow compatibility
- docs and release notes updates for dependency/runtime impact

## Non-Goals
- Feature redesign of ticket policy behavior
- Frontend UX changes unrelated to API contract drift

## Phase 1: Discovery And Baseline
- [ ] Capture baseline versions and dependency tree:
- [ ] `cargo tree -p backend-rs > /tmp/backend-tree-before.txt`
- [ ] Enumerate all direct iroh crates currently used (`iroh`, `iroh-docs`, `iroh-gossip`, `iroh-blobs`, `iroh-relay` transitive)
- [ ] Record baseline verification results:
- [ ] `cargo check --tests`
- [ ] `cargo test --test api`
- [ ] `cargo test --test ticket_store_tests`

## Phase 2: Upgrade Strategy Selection
- [ ] Decide upgrade mode:
- [ ] Option A: all direct iroh crates to latest compatible 0.98.x in one PR
- [ ] Option B: staged update (core iroh first, docs/gossip second)
- [ ] Validate expected transitive alignment before editing:
- [ ] `cargo search iroh --limit 5`
- [ ] `cargo search iroh-docs --limit 5`
- [ ] `cargo search iroh-gossip --limit 5`

## Phase 3: Implementation
- [ ] Update direct dependencies in packages/backend/Cargo.toml to targeted 0.98.x versions
- [ ] Run `cargo update` to refresh Cargo.lock deterministically
- [ ] Resolve compile/API breakages in backend source
- [ ] Resolve test harness breakages (support helpers, fixtures)
- [ ] Keep migration and OpenAPI tooling green during upgrade

## Phase 4: Verification Hardening
- [ ] `cargo check --tests`
- [ ] `cargo test --manifest-path packages/backend/Cargo.toml --test api`
- [ ] `cargo test --manifest-path packages/backend/Cargo.toml --test ticket_store_tests`
- [ ] `pnpm generate:openapi`
- [ ] `pnpm check:openapi:generated`
- [ ] If instability appears, run targeted clean for affected crates, then re-run checks

## Phase 5: CI And Runtime Confidence
- [ ] Ensure CI migration regression step still passes:
- [ ] `migrations_from_copied_legacy_fixture_are_backfilled`
- [ ] Validate Docker backend image build path remains green
- [ ] Smoke-test dev start:
- [ ] `pnpm dev:backend` startup to healthy state

## Phase 6: Documentation And Rollback Notes
- [ ] Update packages/backend/README.md dependency notes if needed
- [ ] Add release note summary in PR description:
- [ ] upgraded crates
- [ ] breaking changes handled
- [ ] rollback command sequence (`git restore Cargo.toml Cargo.lock` + reinstall)

## Risk Register
- API surface changes in iroh-docs causing join/share flow breaks
- Transitive feature mismatches (`num_enum`, relay/protocol crates)
- Runtime behavior shifts under NAT/relay discovery

## Mitigations
- Keep upgrade in isolated PR
- Preserve baseline artifacts for diffing
- Use staged commits by subsystem (deps, compile fixes, tests, docs)
- Gate merge on backend tests + OpenAPI freshness + CI migration step
