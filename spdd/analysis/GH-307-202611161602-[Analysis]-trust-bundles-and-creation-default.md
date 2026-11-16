# Analysis: Trust bundles and a creation-time default

| Field  | Value                                                             |
| ------ | ----------------------------------------------------------------- |
| ID     | GH-307-202611161602-[Analysis]-trust-bundles                      |
| Story  | User Story 307 — Bundle trust grants with a creation-time default |
| Status | Analysis                                                          |
| Author | Automation (baterja)                                            |

## Business input

Source: GitHub issue #307, design settled in chat 2026-11-04 (variant A: explicit bundle, no
wildcard). Depends on #306 (retire wildcard trust grants), closed and verified — the "no wildcard
path" acceptance criterion can pass only because a `space_id: "*"` grant is already refused at the
API and ignored on replay.

- **Goal** — an owner grants a trusted peer read access to every Space they have now in one action,
  decides per peer whether Spaces created later are included, and keeps a visible, revocable
  per-edge record.
- **In scope** — the bundle form of `POST /api/trust/grant`, the bundle-level revoke, the bundle id
  in trust state and in the grant events, the per-peer creation-time default, the create-time
  grants on `POST /api/shareCreate`, and the per-peer view in the peers surface.
- **Out of scope** — wildcard retirement (done in #306), E2E key wrapping (one wrap per edge is a
  later concern), a broader Trust Management UI (#172 stays closed).
- **Constraints** — the backend must keep running on 1 GB, so every addition is per-peer state on an
  existing stream rather than a new table or a new sweep.

## Project fingerprint

- Backend: Rust (axum + iroh), event-sourced per domain. Trust is a projection over the
  `trust:{granter}:{grantee}` stream, cached in `trust_state_cache.state_json`.
- Web: Ripple/TSRX components, with a generated OpenAPI client (`openapi.{json,d.ts}`) and a third
  generated artifact, `openapi.zod.mts`, used by the response-conformance tests.

## Relevant codebase surface

- `packages/backend/src/domain/trust_reducer.rs` — `TrustState { grants: HashMap<String, TrustCaps> }`,
  the three event variants, and the replay guards that drop the retired wildcard key.
- `packages/backend/src/services/trust_service.rs` — grant/revoke/list, all emitting
  `SpaceTrustGranted` / `SpaceTrustUpdated` / `SpaceTrustRevoked` through `emit_strict`.
- `packages/backend/src/handlers/trust.rs` + `routes.rs` — four trust routes registered in three
  places (`#[utoipa::path]`, `paths(...)`, `components(schemas(...))`).
- `packages/backend/src/services/share_service/lifecycle.rs::create_share` — Space creation, the
  point where creation-time grants must be emitted.
- `packages/backend/src/store/event_store.rs::is_terminal` — a stream whose state is empty is
  foldable; the trust arm reads `grants.is_empty()`.
- `packages/backend/src/store/projection_cache/queries.rs` — `trust_caps_for_space`,
  `list_trust_grants_from` (filters out an empty state).
- Consumers of the grant map: `sync/content_discovery.rs` (provider filter),
  `handlers/peer_api.rs` (inbound per-space sheet), `services/revocation_service.rs` (cascade).
- Web: `components/SpaceTrustControls.tsrx` (per-space toggles, rendered from `ShareDetails.tsrx`),
  `components/PeersTab.tsrx` (the peers surface), `components/CreateShareForm.tsrx`,
  `hooks/usePeers.tsrx`, `api-{rest,data,contracts}.mts`, `cache/mutationPolicies.mts`.

## Domain concepts

### Reuse

- **The trust stream as the unit of per-peer state.** Both the bundle id and the creation-time
  default live on `TrustState`, so one cache row answers "what does this peer get from us".
- **`emit_strict` over a slice of events.** A bundle is one append of N events, so a partial write
  cannot happen inside one request.
- **The retired-wildcard guards.** The new bundle variant gets the same `is_wildcard_space` arm as
  the existing grant/update variants.
- **`PeerSession` listing for the peers surface**, extended rather than replaced.

### Extend

- **`TrustGrant`** — from a four-field value nobody read to `{ capabilities, bundle_id }`, the
  per-edge record the bundle-revoke filters on.
- **`TrustGrantInput`** — gains `spaceIds`; `spaceId` becomes the single-Space form of the same
  route, so both shapes share one validation path.
- **`TrustRevokeInput`** — gains `bundleId`.
- **`Share`** — gains an optional `autoGrantedPeers`, present only on the create response, so a
  listing does not report a create-time fact it cannot know.

### Introduce

- **`TrustEvent::BundleTrustGranted`** — one edge of a bundle, carrying the bundle id and the exact
  Space list the owner confirmed. A separate variant rather than two new optional fields on
  `SpaceTrustGranted`: the older events stay byte-compatible without `#[serde(default)]` noise, and
  an event that carries a bundle reads as one.
- **`TrustEvent::NewSpaceDefaultSet`** — the per-peer toggle.
- **`GET /api/trust/peers`** — the per-peer view: granted Spaces, each edge's bundle, and the
  creation-time default in one read.
- **`POST /api/trust/new-space-default`** — sets the toggle.

### Business rules

- **A bundle is not a stored object.** Confirming it emits N explicit per-edge events; revoking one
  edge revokes that Space only, and a bundle revoke removes exactly the edges whose `bundle_id`
  matches.
- **All-or-nothing.** One entry that is empty, `"*"`, duplicated, or not a Space this node holds
  refuses the whole request with `400` before anything is written, so the recorded scope cannot
  differ from the confirmed list.
- **Capabilities are preserved by an update.** Changing a bundle edge's caps in the per-space
  control leaves the edge in its bundle; only a new grant reassigns it.
- **The creation-time default outlives its edges.** It is modelled on `TrustState` and kept out of
  the terminal-stream test, so revoking the last edge does not silently clear the toggle.
- **A creation-time grant names the create action as its bundle** (`new-space:<space id>`), so the
  peers view can show where the edge came from and a bundle revoke can remove it.
- **No code path produces a wildcard grant** — the single form, the list form and the create-time
  path all go through one space validation.

## Risks

- A per-peer toggle on the trust stream is a second meaning for "trust state"; the terminal-stream
  test must change with it or the toggle is folded away on the next compaction.
- The per-edge bundle id is duplicated in every event of a bundle (with the confirmed list). That is
  deliberate: each event stays self-describing, at the cost of repeating a short list N times.
