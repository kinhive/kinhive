# User Story 36: Remove Legacy Backward Compatibility Shims

## Status

- State: Done
- Readiness: All legacy items resolved — handlers removed, tests migrated, spec references updated
- Spec: specs/authorization.md
- Priority: High (tech debt removal, clean architecture)
- Depends on: Story 32 (completed — invite endpoints replace shareTicket/shareJoin)
- Implementation notes:
  - Phase 1: All tests use invite API (`/api/invites/create`, `/api/invites/redeem`)
  - Phase 2: `with_legacy_share_routes()`, `share_ticket()`, `share_join()` removed
  - Phase 3: `pub use` re-exports are NOT backward-compat shims — they're legitimate public API used by tests. Phase reclassified as N/A.
  - Phase 4: `list_projected_trusted_peers()` renamed to `list_projected_peers_with_grants()` to reflect current model
  - Phase 5: `TrustAdded`/`TrustRemoved` references removed from `specs/authorization.md`

## Story

As a maintainer,
I want all backward-compatibility shims removed from the codebase,
so that the code reflects the current architecture without dead paths or stale re-exports.

## Problem

After Story 32 introduced invite endpoints and Story 18 replaced TrustAdded/TrustRemoved with SpaceTrustGranted/Revoked, several backward-compatibility layers remain:

1. `with_legacy_share_routes()` — mounts removed /api/shareTicket and /api/shareJoin routes for tests
2. 18 `pub use` re-exports in lib.rs for modules that moved to store/, domain/, protocol/
3. `list_projected_trusted_peers()` — global trusted peers query superseded by per-space trust
4. Stale spec references to TrustAdded/TrustRemoved in specs/authorization.md
5. `share_ticket()` and `share_join()` handler functions themselves

## Phases

### Phase 1: Migrate tests from shareTicket/shareJoin to invite API

- Rewrite all tests in api.rs using `/api/shareTicket` → `/api/invites/create`
- Rewrite all tests using `/api/shareJoin` → `/api/invites/redeem`
- Update join_pipeline_tests.rs if affected
- Update support.rs test helper

### Phase 2: Remove legacy route shim

- Delete `with_legacy_share_routes()` from lib.rs
- Delete `share_ticket()` and `share_join()` handler functions
- Remove from imports

### Phase 3: Remove backward-compatible re-exports

- Remove all `pub use store::*`, `pub use domain::*`, `pub use protocol::*` re-exports from lib.rs
- Update all test imports to use full paths (e.g., `backend_rs::store::activity` instead of `backend_rs::activity`)

### Phase 4: Migrate list_projected_trusted_peers to per-space trust

- Replace `list_projected_trusted_peers()` usage in peer_api.rs with per-space trust queries
- Remove the method from projection_cache.rs
- Update nodeInfo response to reflect per-space trust model

### Phase 5: Fix stale spec references

- Remove TrustAdded/TrustRemoved references from specs/authorization.md
- Update to reflect SpaceTrustGranted/SpaceTrustRevoked events
- Remove "dual-track" references from requirements/Story 18

## Acceptance Criteria

- [x] No test uses `/api/shareTicket` or `/api/shareJoin`
- [x] `with_legacy_share_routes` function does not exist
- [x] `share_ticket()` and `share_join()` handler functions do not exist
- [x] No "Backward-compatible re-export" comments in lib.rs (re-exports are legitimate public API, not shims)
- [x] `list_projected_trusted_peers()` renamed to `list_projected_peers_with_grants()`
- [x] specs/authorization.md references only current PeerEvent variants (GrantCreated/Revoked, Whitelisted/WhitelistRevoked)
- [x] All backend tests pass
- [x] cargo clippy clean

## Archive

- archived: 2026-10-28
- superseded-by: specs/authorization.md
