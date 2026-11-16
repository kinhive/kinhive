# Prompt: One revocation service owns the event set

## Context

Read `spdd/analysis/GH-170-202611160111-[Analysis]-revocation-service.md` first. It records the
settled forks: a pure fact→event function as the unit-tested core, the trust gate keyed on the
per-Space entry of a row this node holds, no trust event on the owner side (AUTH-041), the caller
keeping its own domain events, and AUTH-041 rather than AUTH-042.

Story: GH-170. Branch `feat/170-revocation-service`, stacked on `main` @ `507d2a5`.

## What to build

1. **`packages/backend/src/services/revocation_service.rs`** — `RevokedGrant { node_id, share_id }`;
   `GrantRemoval { grants, stopped_shares, fully_revoked_peers, whitelist_lost_peers }` with
   `Default`; `HeldTrustGrants { our_node_id, grants: BTreeSet<(granter, space)> }` with
   `none`, `from_rows` (strip `trust:` and the `:{us}` suffix, one pair per Space the row names),
   `load` (over `list_all_trust_state_cache_rows`) and `holds`;
   `events_for_grant_removal(&removal, &held) -> Vec<DomainEvent>`;
   `apply_side_effects(state, &removal)` (read-sync stops, then `auth.revoke` +
   `auth.disconnect_peer`); `revoke_grants(state, &removal, caller_events)`.
   The gate is `if !held_trust.holds(&grant.node_id, &grant.share_id) { continue }` on the
   `SpaceTrustRevoked` loop.

2. **`packages/backend/src/services/mod.rs`** — `pub mod revocation_service;`.

3. **`packages/backend/src/services/peer_service.rs`** — `revoke_peer` and `revoke_peer_share`
   build a `GrantRemoval` and call `revoke_grants`; both keep their public signatures and their
   result types. `revoke_peer` still validates the peer id. `enforce_authorization_once` builds
   one `GrantRemoval` from `affected_grants` and passes the ticket events as `caller_events`,
   keeping its `return 0` on a failed emit.

4. **`packages/backend/src/handlers/tickets.rs`**, **`handlers/entitlements.rs`**,
   **`services/share_service/lifecycle.rs`** — same shape; the ticket/entitlement events and the
   Space's `WatcherStopped`/`AllStopped` go in as `caller_events`. No path builds a
   `PeerEvent::GrantRevoked` any more (AC1's grep).

5. **`specs/authorization.md`** — AUTH-041 states the directional rule; `§ Peer Revocation`,
   `§ Per-Share Peer Revocation`, `§ Ticket Revocation Cascade` and the `§ Directional Trust Model`
   lifecycle bullet describe the trust event as conditional on the revoker holding the row.
   **`specs/ticket-lifecycle.md`** `§ Entitlement Revocation` says the same for the entitlement
   cascade.

6. **Tests** — two unit tests in the service module (`events_for_grant_removal_joiner_side_*`,
   `events_for_grant_removal_owner_side_*`) and six event-set integration tests in
   `packages/backend/tests/api_grants.rs`, one per entry point, read from the event log via
   `load_stream`, each asserting the peer stream, the trust stream and the sync stream. The
   existing `revoke_share_drops_the_provider_from_trusted_discovery` stays untouched and green.

## Verify

`cargo nextest run --lib -E 'test(events_for_grant_removal)'` (2 passed),
`--test api_grants` (22 passed), `bash scripts/check-spec-links.sh` (exit 0),
`cargo clippy --tests -- -D warnings`, `cargo fmt --all --check`, and
`git diff --stat origin/main -- packages/web/src/client/generated packages/backend/openapi*`
empty.
