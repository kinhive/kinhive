# Prompt: A device name the operator chooses, local to the observing node

## Context

Read `spdd/analysis/GH-499-202611152320-[Analysis]-device-labels.md` first. It records the settled
forks: the label is local and never on the wire, one per device rather than per share, it rides the
existing `peer:<node_id>` stream as `PeerEvent::Labelled`, it survives a grant revocation, and an
unnamed device falls back to the short id.

Story: GH-499. This branch stacks on `main` @ `6dfa655`.

## What to build

1. **`packages/backend/src/domain/peer_reducer.rs`** — `PeerAccessState.label: Option<String>` with
   `#[serde(default)]`; `PeerEvent::Labelled { label: Option<String> }` placed before the
   `#[serde(other)] Unknown` arm; the reducer sets it and every other arm copies it through
   (`GrantCreated`, `GrantRevoked`, `AllGrantsRevoked`), so a revoke does not clear the name.

2. **`packages/backend/src/domain/events.rs`** — `PeerEvent::Labelled { .. } => "PeerLabelled"` in
   `event_type`.

3. **`packages/backend/src/store/projection_cache/replay.rs`** — the grant-materialization match
   treats `Labelled` as carrying no grant, beside `Whitelisted`/`WhitelistRevoked`/`Unknown`.

4. **`packages/backend/src/services/peer_service.rs`** — `peer_label` (read the state and take
   `.label`) and `set_peer_label` (validate the peer id, normalize the label, emit one strict
   event). `normalize_label` trims, refuses empty/over-64-characters/control-character values with
   `400`, and counts characters rather than bytes.

5. **`packages/backend/src/handlers/peer_api.rs`** — `display_name` on `PeerSessionResponse` and
   `SharePeerResponse` with `skip_serializing_if = "Option::is_none"`; `PeerLabelInput` /
   `PeerLabelResponse`; the `peer_label` handler. Both read paths take the label from
   `peer_service::peer_label` and degrade to unnamed rather than failing the listing.

6. **`packages/backend/src/routes.rs`** — register `peer_label` in all three places: the
   `#[utoipa::path]` attribute, the `paths(...)` list and the `components(schemas(...))` list, plus
   the `.route("/api/peers/label", post(peer_label))` line. Verify by grepping the generated
   `openapi.json` for `peers/label`; a build succeeds and emits nothing for an unregistered route.

7. **`packages/backend/tests/api_peers.rs`** — the four bound tests, over two real nodes joined by
   an invite so the grant and the peer stream both exist: round trip through both listings, clear
   removes the field, overlong/control/blank refused with the stored label unchanged, and the label
   returning after a revoke-then-regrant.

8. **`packages/backend/tests/projection_cache_tests.rs`** — `peer_label_survives_a_projection_rebuild`:
   append the events, assert the cache has no label yet, rebuild, assert the label is there. The
   first assertion is what proves the value came from the event log rather than a side table.

9. **`packages/backend/tests/reducer_tests.rs`** — the reducer arms: set and clear, and the label
   surviving `GrantCreated` and `AllGrantsRevoked`.

10. **`packages/web/src/client/utils/formatters.mts`** — `shortPeerId`, moved out of
    `SharePeerList.tsrx` so both components share one definition.

11. **`packages/web/src/client/components/PeersTab.tsrx`** — render `displayName ?? shortPeerId`,
    and an inline rename control: a tracked editing peer id, a draft value, a save that awaits the
    host callback and closes the field, a cancel, and the two validation messages. The row must not
    render the full hex id anywhere.

12. **`packages/web/src/client/components/SharePeerList.tsrx`** — render the name when set, falling
    back to `Device <short id>`.

13. **`packages/web/src/client/hooks/usePeers.tsrx`**, **`App.tsrx`** — `renamePeer` calls
    `apiDataClient.labelPeer` and re-reads the list; `App` passes it to `PeersTab` and re-reads the
    summary list as the revoke path already does.

14. **`packages/web/src/client/api-rest.mts`**, **`api-data.mts`**, **`api-contracts.mts`**,
    **`cache/mutationPolicies.mts`** — `labelPeer`, its data-client wrapper, the two contract types
    and the `peerLabel` mutation policy invalidating `peers` and the `shares/peers` prefix.

15. **`packages/web/src/client/i18n/{en,pl}.mts`** — `peers.nameLabel`, `peers.nameEdit`,
    `peers.nameSave`, `peers.nameRequired`, `peers.nameTooLong`. Copy says "Nazwa urządzenia" /
    "Device name"; the banned-wording test rejects `peer`, `node`, `ticket`, `entitlement` and
    `mount` in any dictionary value.

16. **`packages/web/src/client/testUtils/PeersTabHarness.tsrx`** and
    **`components/__tests__/{PeersTab,SharePeerList}.test.mts`** — the harness plays the tab's host
    with a tracked list so a rename is observable without remounting; the two bound component tests.

17. **`specs/authorization.md`** — § "Peer Labels" with PEERLABEL-001..004;
    **`specs/api-surface.md`** — the `POST /api/peers/label` row and the extended `/api/peers` row;
    **`specs/ui-components.md`** — PEERTAB-002 and the spec link.

18. Regenerate `openapi.json`, `openapi.d.ts` and `openapi.zod.mts` with `pnpm generate:openapi`.
