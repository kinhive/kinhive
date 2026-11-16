# Prompt: Trust bundles and a creation-time default

## Context

Read `spdd/analysis/GH-307-202611161602-[Analysis]-trust-bundles-and-creation-default.md` first. It
records the settled design: a bundle is N explicit per-Space edges (never a wildcard), the bundle id
lives on the per-edge trust state beside the capabilities, a bundle request is all-or-nothing, and
the creation-time default is per-peer state on the same trust stream.

Story: GH-307. This branch stacks on `main` @ 93ffedb.

## What to build

1. **`packages/backend/src/domain/trust_reducer.rs`** — `TrustGrant { capabilities, bundle_id }`
   replaces the four-field value nobody read; `TrustState.grants: HashMap<String, TrustGrant>` plus
   `include_in_new_spaces: bool` (`#[serde(default)]`); `spaces_in_bundle(&self, bundle_id)` returns
   the sorted Spaces an edge's bundle owns. New variants `BundleTrustGranted { space_id,
capabilities, bundle_id, bundle_spaces, .. }` and `NewSpaceDefaultSet { .. }`; both get a
   wildcard guard, `SpaceTrustUpdated` keeps the edge's existing bundle id, and every other arm
   carries `include_in_new_spaces` through.

2. **`packages/backend/src/domain/events.rs`** — event-type strings for the two new variants.

3. **`packages/backend/src/services/trust_service.rs`** — `grant_trust` / `grant_bundle` return a
   `GrantOutcome` (bundle id, confirmed list, created/updated counts); `grant_bundle` validates the
   list (non-empty, no duplicate, no wildcard, every Space held by this node) and appends N events
   in one `emit_strict`; `revoke_bundle` emits one revoke per edge whose `bundle_id` matches;
   `set_new_space_default`; `peers_with_new_space_default`; `grant_new_space_defaults` (called by
   Space creation, bundle id `new-space:<space id>`); `list_peer_trust` for the per-peer view.

4. **`packages/backend/src/handlers/trust.rs`** — `spaceIds` on the grant input (exactly one of
   `spaceId`/`spaceIds`), `bundleId` on the revoke input (exactly one of `spaceId`/`bundleId`), the
   counts in both responses, `GET /api/trust/peers` and `POST /api/trust/new-space-default`.

5. **`packages/backend/src/routes.rs`** — register both new routes in all three places and verify by
   grepping the generated `openapi.json` for `trust/peers` and `new-space-default`.

6. **`packages/backend/src/services/share_service/lifecycle.rs`**, **`handlers/shares.rs`**,
   **`api_types.rs`** — `create_share` emits the creation-time grants and reports the peers;
   `Share.autoGrantedPeers` is `Option`, present only on the create response.

7. **`packages/backend/src/store/`** — the trust terminal-stream test also reads
   `include_in_new_spaces`, so the toggle is not folded away; `list_trust_grants_from` keeps a peer
   whose only trust state is the toggle; every consumer of the grant map reads
   `grant.capabilities`.

8. **`packages/backend/tests/api_trust.rs`** — the seven bound tests: bundle grant, all-or-nothing
   refusal (unknown, wildcard, duplicate, empty, both/neither form), create-time grant, single-edge
   revoke, bundle revoke, per-peer view.

9. **`packages/backend/src/domain/trust_reducer.rs` (tests), `tests/reducer_tests.rs`** — the reducer
   arms: bundle id recorded with the confirmed list, an update keeping the bundle id, the wildcard
   bundle event ignored, the toggle surviving a revoke.

10. **`packages/web/src/client/`** — the per-peer view in `PeersTab.tsrx` (granted Spaces, their
    bundle, the creation-time toggle), the recipient list in `CreateShareForm.tsrx` before
    confirming, and the client plumbing (`api-rest.mts`, `api-data.mts`, `api-contracts.mts`,
    `cache/mutationPolicies.mts`, `hooks/usePeers.tsrx`, `App.tsrx`).

11. **`specs/authorization.md`** — TRUST-001/002/003 rewritten for both forms, and TRUST-006..008
    for bundles, the creation-time default and the per-peer view; `specs/api-surface.md` and
    `specs/ui-components.md` follow.

## Verification

- `cargo nextest run --workspace -E 'test(/trust/)'`
- `cargo nextest run --workspace --test-threads 2 -E 'not test(stalled_sync_round_does_not_wedge_a_joined_space)'`
- `pnpm check:openapi:generated`
- `pnpm --filter @kinhive/web test:unit`
