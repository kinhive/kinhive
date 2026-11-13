# Prompt: Move the join pipeline steps into `services/join_service.rs`

## Context

Read `spdd/analysis/GH-326-202611130300-[Analysis]-higher-risk-module-splits.md` first. It records
the item inventory of `handlers/join_pipeline.rs` on `main` @ `01d1500` and why the steps belong in
the service layer.

Story: GH-326, split 5 of 5. This branch stacks on `main` @ `01d1500`.

## What to build

`packages/backend/src/handlers/join_pipeline.rs` (752 lines) holds eight numbered pipeline steps,
the startup resume, the sync supervisor with its five timing constants, and three intermediate
types. None of it is HTTP handling: `handlers/invites.rs::invite_redeem` calls
`invite_service::redeem_invite`, which calls the steps.

1. `packages/backend/src/services/join_service.rs` takes the whole body: the three intermediate
   types (`ValidatedLocalTicket`, `ValidatedEntitlement`, `ImportedDoc`), the eight steps, the
   startup resume, `spawn_sync_supervisor` with its constants, and the private helpers.
2. `packages/backend/src/handlers/join_pipeline.rs` becomes a facade that re-exports the service
   module, so `handlers::join_pipeline::<item>` keeps resolving for `startup.rs`,
   `invite_service.rs` and the six integration-test files that name it.
3. `services/mod.rs` declares the new module.

## Constraints

- **Byte-for-byte item bodies.** Every function, struct and doc comment moves unchanged. The only
  edits are the module header, the import block, and the two `super::shares::` call paths, which
  become direct imports of `crate::services::share_service`.
- The facade is a re-export, not a wrapper: no signature changes, no new argument, no `pub(crate)`
  narrowing. Every item that was `pub` stays `pub`.
- Two spec citations name the old path and move with the code: `specs/conformance-audit.md`
  (CONFORM-003) and `specs/sync-reconciliation.md` (SYNC-002).
- English in code and comments; comments state the present, never history.
- `cargo fmt --all --check`, `clippy --tests -D warnings`, `join_pipeline_tests`, `claim_security`
  and `sync_session_recovery` must pass.
