# User Story 35: Consistent Project Identity and Naming

## Status

- State: Draft
- Readiness: Needs naming decision
- Priority: Low (housekeeping)
- Depends on: None

## Story

As a contributor and user,
I want the project to have a single, consistent name across all artifacts,
so that package names, crate names, Docker images, documentation, and the repository itself all refer to the same identity.

## Problem

The project currently uses multiple names across different layers:

| Location          | Current name                           | Notes                          |
| ----------------- | -------------------------------------- | ------------------------------ |
| GitHub repo       | `kinhive`                       | Original name, visible in URLs |
| Root package.json | `kinhive`                           | npm workspace name             |
| Web package       | `@kinhive/web`                      | Scoped npm package             |
| Backend crate     | `backend-rs`                           | Cargo crate name               |
| Docker images     | `kinhive-backend`, `kinhive-web` | docker-compose                 |
| Docker network    | `kinhive-network`                   | docker-compose                 |
| Container names   | `kinhive-peer-1-*`                  | docker-compose                 |
| tracing filter    | `backend_rs=info`                      | EnvFilter default              |
| Invite prefix     | `shinv1_`                              | "kinhive invite v1"             |
| README heading    | (varies)                               |                                |

Neither "kinhive" nor "kinhive" reflects the project's current direction. The invite prefix `shinv1_` encodes the old "kinhive" name.

## Scope

### Must rename (code/config changes)

- [ ] Root `package.json` name
- [ ] `@kinhive/web` package scope/name
- [ ] `backend-rs` crate name in `Cargo.toml`
- [ ] Docker image names in `docker-compose.yml`
- [ ] Docker container/network names
- [ ] tracing EnvFilter default string
- [ ] `INVITE_PREFIX` constant (currently `shinv1_`)
- [ ] All internal references in scripts, CI, docs

### Should rename (visible but lower impact)

- [ ] GitHub repository name (requires redirect setup)
- [ ] README title and references
- [ ] SPDD artifact naming prefix (currently `GGQPA-`)

### Out of scope

- Domain/hosting changes
- npm registry publishing (not published)
- crates.io publishing (not published)

## Technical Notes

- `pnpm-workspace.yaml` filter patterns use package names - must update together
- `turbo.json` pipeline references use package names
- The invite prefix change requires a migration path: accept both old and new prefix during transition, then drop old
- GitHub repo rename creates automatic redirects for existing links
- Cargo crate rename: update `Cargo.toml` name + all `use backend_rs::` imports + tracing filter
- No published packages means no backward-compat concern for npm/crates names

## Checklist for Execution

1. Choose final project name (user decision)
2. Update all references in a single atomic commit
3. Verify: `pnpm install && pnpm build && cargo test && pnpm test:frontend`
4. Update invite prefix with dual-accept transition period
5. Rename GitHub repo last (after all references updated)
