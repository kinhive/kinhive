# Spec: Authorization

> Living specification — always reflects current expected behavior. Updated in the same PR that changes behavior.

## Contents

- [Peer Identity via TLS](#-peer-identity-via-tls)
- [Whitelist Enforcement](#-whitelist-enforcement)
- [Blob-Level Authorization](#-blob-level-authorization)
- [Whitelist and Trust Persistence](#-whitelist-and-trust-persistence)
- [Ticket-Based Access](#-ticket-based-access)
- [Re-Share Transitivity](#-re-share-transitivity)
- [Transitive Re-Share Write Forward](#-transitive-re-share-write-forward)
- [Entitlement Model](#-entitlement-model)
- [Entitlement Claim Flow](#-entitlement-claim-flow)
- [Self-Join Rejection](#-self-join-rejection)
- [Entitlement Security Properties](#-entitlement-security-properties)
- [Peer Revocation](#-peer-revocation)
- [Per-Share Peer Revocation](#-per-share-peer-revocation)
- [Revocation Boundary](#-revocation-boundary)
- [Ticket Revocation Cascade](#-ticket-revocation-cascade)
- [Peer Grant Updates](#-peer-grant-updates)
- [Peer Labels](#-peer-labels)
- [Periodic Authorization Enforcement](#-periodic-authorization-enforcement)
- [Sync-Loop Pre-Cycle Authorization Check](#-sync-loop-pre-cycle-authorization-check)
- [Defence-in-Depth Layers](#-defence-in-depth-layers)
- [Space Control Plane](#-space-control-plane)
- [Directional Trust Model](#-directional-trust-model)
- [Trust API Contract](#-trust-api-contract)
- [Event Compaction](#-event-compaction)

## § Peer Identity via TLS

<!-- Informed by: spdd/analysis/03-connection-security-design.md -->

Iroh uses TLS 1.3 with RFC 7250 Raw Public Keys. Each node's Ed25519 keypair is its identity. After the QUIC handshake, the remote peer's `EndpointId` is cryptographically established.

## § Whitelist Enforcement

<!-- Informed by: spdd/analysis/03-connection-security-design.md -->

After every incoming TLS handshake on managed ALPNs (iroh-docs, iroh-blobs, iroh-gossip), the remote peer's `EndpointId` can be checked against an in-memory whitelist:

- **Open mode** (default): All peers are accepted, while document and entitlement authorization still happen at the ticket/protocol layer.
- **Strict mode**: Set `IROH_PEER_WHITELIST=strict` to reject peers that are not in the in-memory whitelist.
- Unmanaged ALPNs always pass through (e.g., custom sub-protocols).

The whitelist check happens after the TLS handshake is complete. An unknown peer can initiate a full 1-RTT handshake and only gets rejected once the handshake finishes.

## § Blob-Level Authorization

<!-- Informed by: kinhive-review-2026-10 SEC-005 -->

Every incoming iroh-blobs `get`, `get_many` and `observe` request is intercepted and authorized per blob hash. Authorization is deny-by-default:

**Trust boundary TB-BLOB** — peer blob requests (`get`, `get_many`, `observe`) reach the blob store only through this authorization. Validation contract: the (hash, requester) pair resolves to a tracked hash plus a projected peer grant for a share referencing that hash (or a hash on the `InternalBlobAllowList`), and every other combination — including a failing store — is denied. Enforcing test module: `packages/backend/tests/blob_auth_security.rs`.

- **AUTH-006 (MUST).** For v1 Spaces, a hash is **tracked** when a share's document manifest references it. A hash referenced only by owned v2 Spaces is decided by AUTH-054. All entry kinds count (`file:`, `meta:file:`, `meta:name`, …) — share metadata blobs are share-scoped and require the same grant as file content; nothing is implicitly internal. <!-- invariant: AUTH-006 -->
- **AUTH-007 (MUST).** A v1 hash is allowed only when the requesting peer holds a projected peer grant for at least one v1 share referencing it; owned v2 hashes follow AUTH-054. <!-- invariant: AUTH-007 -->
- **AUTH-008 (MUST).** A hash no Space references is denied unless it sits on the explicit `InternalBlobAllowList` (empty in production). <!-- invariant: AUTH-008 -->
- **AUTH-009 (MUST).** Store errors during grant lookup deny the request (fail closed); sync retries. <!-- invariant: AUTH-009 -->
- **AUTH-010 (MUST).** The hash → share index is rebuilt from the persisted doc manifests at startup, before the router accepts connections, and kept current on every doc entry publication and sync cycle; owned v2 hashes enter it from the storage sections of the pages the node holds. <!-- invariant: AUTH-010 -->
- **AUTH-020 (MUST).** Authorization covers whole raw blobs only. iroh-blobs serves the range at offset 0 as the requested blob and every range at offset >= 1 as the child of a `HashSeq` root, which it reads and sends without a second authorization check — so a `get` whose selection does not address exactly its own root blob at offset 0 is refused with the permission abort instead of partially served, and a `get_many` batch is refused when a selection falls outside its own hashes (`ranges[i]` selects `hashes[i]` there) or repeats past the batch. A collection request (`GetRequest::all`) is denied with them: when collections are introduced, the denial is relaxed deliberately, with per-child authorization. Bound tests: `get_with_child_offsets_is_denied` (`packages/backend/tests/blob_auth_security.rs`), `get_must_select_the_root_blob_only` and `get_many_ranges_must_stay_inside_the_batch` (`packages/backend/src/protocol/blob_auth.rs`). <!-- invariant: AUTH-020 -->
- **AUTH-021 (MUST).** A refusal MUST NOT be attributable from the work it costs. An untracked hash and a tracked hash the peer holds no grant for run the same share-index read and the same peer grant projection before the decision is taken, and a `get_many` batch examines every hash before it is answered instead of stopping at the first refusal. Every refusal leaves as the same permission abort, so neither latency nor batch position tells a peer whether a hash is tracked or which entry failed. Allowed requests keep one share-index read and one grant projection. Bound tests: `deny_paths_do_equal_work`, `get_many_examines_every_hash_before_denying` (`packages/backend/tests/blob_auth_security.rs`). <!-- invariant: AUTH-021 -->

## § Whitelist and Trust Persistence

<!-- Informed by: [User-story-12] -->

Peer trust and whitelist state is event-sourced and rebuilt from peer projections at startup.

On startup:

1. `SqliteTicketStore` rebuilds `peer_state_cache` by replaying `peer:*` event streams.
2. `AuthHook` is seeded from projected peers whose state has `whitelisted = true`.
3. Peer lists are derived from projected peers whose state has active grants (grant count > 0).

The source events are `PeerEvent::GrantCreated`, `PeerEvent::GrantRevoked`, `PeerEvent::AllGrantsRevoked`, `PeerEvent::Whitelisted`, and `PeerEvent::WhitelistRevoked`.

## § Ticket-Based Access

<!-- Informed by: spdd/analysis/03-connection-security-design.md, spdd/analysis/08-ticket-architecture-design.md -->

An iroh `DocTicket` is not addressed to a specific peer. It contains:

- The owner's node address + relay URLs
- A `NamespaceCapability` (Read or Write access to the document)
- The owner's node public key

Any holder of the ticket can join the document. The ticket provides transport-level access.

## § Re-Share Transitivity

<!-- Informed by: [User-story-70] -->

Access obtained through a ticket can be passed on. The rules below are pinned by three-peer scenarios (`packages/backend/tests/three_peer_transitivity.rs`), not assumed.

- **AUTH-015 (MUST).** A joiner may issue a ticket for a Space it joined, and every ticket it mints is Read-mode: re-shared access never exceeds the re-sharer's own capability, so no chain through non-owners reaches Write. Bound tests: `read_joiner_re_share_outcome_is_pinned`, `access_through_read_joiner_never_exceeds_read`. <!-- invariant: AUTH-015 -->
- **AUTH-016 (MUST).** Revocation is local to the revoking node. Revoking the peer a third peer obtained access through removes that peer's grants and whitelist entry on the revoker, while the second-generation grant keeps working across the enforcement sweep and restarts of every peer. An isolated re-share edge is never reached by an upstream revocation (AUTH-037); delegated minting — the only chain that cascades (P-CAP-13) — does not exist in this tree yet. Bound test: `revoking_the_middle_peer_does_not_cascade_to_third_peer`. <!-- invariant: AUTH-016 -->
- **AUTH-017 (MUST).** A read-only joiner serves blobs it holds under the same blob-level authorization as the owner: any peer holding a projected grant for a share that references the hash may fetch it from any provider, owner or joiner. Bound test: `read_joiner_serves_held_content_after_owner_departs`. <!-- invariant: AUTH-017 -->
- **AUTH-018 (MUST).** A peer without a projected grant is refused by every provider, owner and joiner alike, both at the authorization gate and on the blob wire, and the bytes never reach its store. Bound test: `unauthorized_peer_is_refused_by_owner_and_read_joiner`. <!-- invariant: AUTH-018 -->
- **AUTH-031 (MUST).** The owner A of Space S observes a peer C only through something C did that names S: C's own traffic to A under a grant naming S, or a `can_discover` grant from C to A whose `spaceId` is S. Nothing a third party does can reveal C to A — neither a re-share through B, nor C's traffic to B, nor B's grants to C. **Not met:** three channels carry an identity past that rule. A blob request names no Space, so a fetch is authorized by hash across every share instead of for the Space that grants it (#304). Docs sync has no per-Space admission gate, so a peer admitted to the Space's namespace — which every re-shared peer holds — can sync the Space with the owner. The Space's sync swarm is one gossip topic, and iroh-gossip's HyParView forwards a `Join` to its active view, so an owner learns a downstream peer's node id when that peer subscribes. No test is bound while the statement is unmet; each blocker closes on its own story. <!-- invariant: AUTH-031 -->

## § Transitive Re-Share Write Forward

<!-- Informed by: spdd/analysis/GGQPA-XXX-202610251130-[Analysis]-transitive-reshare-privacy.md, spdd/analysis/GGQPA-XXX-202610251439-[Analysis]-story79-revocable-write-model-redesign.md -->

A re-share edge is an app-level capability one node grants another for one Space. It is independent of the iroh namespace capability, so a node that joined read-only can hand a write capability onward without ever holding the Space's namespace secret. Write operations travel on their own ALPN (`/kinhive/reshare-write/1`) and are applied by the re-sharer in its own mirror domain; the upward hop depends on the re-sharer's own access to the Space. Edges are event-sourced on `edge:*` streams, so revocation is recorded rather than deleted.

- **AUTH-032 (MUST).** A node may grant a downstream peer `Read` or `Write` on a Space through a re-share edge without holding the Space's namespace secret, and without an ownership check: a read-only joiner grants `Write` while it holds only `Read`. Admission never consults the iroh namespace capability. Bound test: `read_joiner_offers_write_edge_without_reaching_the_owner`. <!-- invariant: AUTH-032 -->
- **AUTH-033 (MUST).** An invite created without an explicit edge capability offers `Read`; `Write` is a deliberate per-invite grant. The default leaves every invite-only-Read scenario unchanged. Bound test: `re_share_invite_defaults_to_a_read_edge`. <!-- invariant: AUTH-033 -->
- **AUTH-034 (MUST).** A write operation is admitted only when the connecting peer holds a live `Write` edge for the named Space, resolved from the QUIC/TLS peer id rather than from the payload, and a refusal happens before any filesystem or store write. An edge-projection read failure fails closed. Bound test: `write_forward_without_an_active_edge_is_denied_before_disk`. <!-- invariant: AUTH-034 -->
- **AUTH-035 (MUST).** An admitted operation is applied in the re-sharer's own mirror domain through handle-bound `SafeRoot` containment (DOC-KEY-006, DOC-KEY-007) — refusing symlinks and streaming stored blobs to fresh temporary inodes without materializing full files in RAM — and recorded against the edge's provenance author. Where the re-sharer's own access to the Space is read-only, the change does not enter the shared namespace at all and no app-level side channel carries it upward. Bound tests: `downstream_write_stays_in_the_resharers_domain_when_upstream_is_read`, `downstream_write_and_delete_refuse_symlink_escape`, `downstream_put_never_writes_through_outside_hardlink`. <!-- invariant: AUTH-035 -->
- **AUTH-036 (MUST).** Where the re-sharer's own access to the Space is write, a downstream-origin change is republished into the shared namespace authored by the re-sharer's per-space author, never by the original writer, so the upstream owner observes only the re-sharer's authorship. Bound test: `downstream_write_is_republished_as_the_resharers_own_author`. <!-- invariant: AUTH-036 -->
- **AUTH-037 (MUST).** A re-share edge is isolated by default: revoking the re-sharer's own upstream access neither revokes nor disables the edges it issued, and those edges survive restarts. Cascade is confined to delegated-mint chains (P-CAP-13, not implemented in this tree), never to an isolated re-share. Bound test: `revoking_the_upstream_peer_leaves_the_downstream_edge_active`. <!-- invariant: AUTH-037 -->
- **AUTH-038 (MUST).** A `put` operation is applied only when its content is obtainable from the payload's hash — locally, or from the sender — and the declared size matches; otherwise it is refused instead of applied with missing bytes. The publisher registers `(space, hash)` in its blob share index before sending. Bound test: `write_op_for_unregistered_content_is_refused`. <!-- invariant: AUTH-038 -->
- **AUTH-039 (MUST).** Per-hop privacy holds: every node's `/api/peers`, `/api/sharePeers` and trust views reflect only its own grants and trust pairs, so an owner observes a downstream peer only through a direct grant naming that Space. A re-share edge never becomes a grant, a peer-list entry or a trust pair on any upstream node. Bound test: `read_joiner_offers_write_edge_without_reaching_the_owner`. <!-- invariant: AUTH-039 -->
- **AUTH-040 (MUST).** Every ticket minted at any hop of a re-share chain is Read-mode at the transport layer, including tickets minted by a node that holds write access upstream, so the namespace secret never crosses a re-share boundary. Bound test: `every_re_share_ticket_is_read_mode_at_the_transport_layer`. <!-- invariant: AUTH-040 -->
- **AUTH-043 (MUST).** A grant removal on the node that issued a re-share edge MUST revoke the re-share edges it issued toward that peer for that Space in the same event batch, so a peer whose grant is gone can no longer submit write-forward operations. Revoking an **upstream** peer does not reach the edges a re-sharer issued to its own downstream peers (AUTH-037). Every removal path funnels through one revocation service — `tickets/revoke`, `entitlements/revoke`, the expiry sweep, `peers/revoke`, `peers/revokeShare` and `shareRemove` — so the `edge:{edge_id}` stream carries `EdgeRevoked` beside the `GrantRevoked` that caused it and the next operation is refused with `ReshareError::NoActiveWriteEdge`. Bound tests: `every_grant_removal_path_revokes_the_edge_it_issued`, `revoking_the_grant_revokes_the_edge_it_issued`. <!-- invariant: AUTH-043 -->

## § Entitlement Model

<!-- Informed by: spdd/analysis/03-connection-security-design.md, spdd/analysis/08-ticket-architecture-design.md -->

When a share owner issues a ticket, one or more entitlement events are created:

- Each entitlement has a unique random UUID
- It is linked to a ticket stream by `issued_ticket_id`
- It starts pending with no projected `grantee_node_id`
- It can be configured with `max_uses`, expiry constraints, and a per-entitlement Cedar policy

`max_uses` defaults to 1: one invitation link admits exactly one peer unless issuance asks for more. Each successful claim binds its own entitlement to the claiming node (`grantee_node_id`), so a multi-use entitlement never leaves two peers sharing one grant. The ticket's own `max_uses` is the number of claimable links it carries: each issuance raises it by the links it mints (`specs/ticket-lifecycle.md` § "Ticket Issuance").

Entitlement state is materialized from the event log into ticket projections.

## § Entitlement Claim Flow

<!-- Informed by: spdd/analysis/03-connection-security-design.md -->

When a joiner calls `shareJoin` with an `entitlementId`:

1. **AUTH-001.** The entitlement MUST exist in the projection and not be expired or revoked (claimability per state is settled by the Entitlement Lifecycle matrix below). An unbound pending entitlement past its link deadline counts as expired and the claim is denied with `invite link expired`; a bound entitlement keeps the link it redeemed (`specs/ticket-lifecycle.md` § "Invite Link Lifetime") <!-- invariant: AUTH-001 -->
2. If `grantee_node_id` is NULL, an `EntitlementClaimed` event binds it to the joiner's nodeId
3. **AUTH-002.** If `grantee_node_id` is already set, it MUST match the requester — otherwise the join is rejected <!-- invariant: AUTH-002 -->
4. **AUTH-019.** The issued ticket's own Cedar policy MUST be evaluated before every claim, identically on the local join path and on the remote entitlement-claim ALPN, with `useCount` set to the ticket's projected consumer count (`projected_consumer_count`, never the record's stale `use_count`); a consumer already bound to the ticket is judged with `useCount = 0`, so its re-claim stays idempotent and consumes no further slot. A ticket with no stored policy denies on both paths, and a failed consumer-count lookup denies too — absence is never a licence (AUTH-009 is the same rule for blob requests). Constraints tightened after issue reach both paths through this gate because the ticket policy is regenerated from the current constraint set (`specs/ticket-lifecycle.md` § "Ticket Constraint Updates"). Bound tests: `ticket_consumed_by_a_join_denies_a_remote_claim_on_a_reissued_entitlement`, `remote_claim_follows_constraints_tightened_after_issue`, `reclaim_by_the_bound_node_stays_idempotent`, `ticket_without_policy_denies_remote_claim`, `step1_rejects_ticket_without_policy` <!-- invariant: AUTH-019 -->
5. **AUTH-003.** The entitlement's Cedar policy MUST be evaluated on every claim, identically on the local join path and on the remote entitlement-claim ALPN <!-- invariant: AUTH-003 -->
6. **AUTH-004.** On success, projected `use_count` increments; once `use_count` reaches `max_uses` further claims are denied — use-count exhaustion gates new claims only and MUST NOT cascade into grant revocation, so the grant of an already-claimed join stays valid (expiry is different: it additionally cascades into grant revocation at the enforcement sweep — § Periodic Authorization Enforcement) <!-- invariant: AUTH-004 -->
7. **AUTH-005.** Claims sharing an issued ticket MUST be serialized (per-ticket lock) and every projection is re-read under it, so a concurrent claimant is rejected at step 2/3 instead of racing the binding; `GrantCreated` is emitted only for the binding winner. The per-ticket lock registry MUST hold an entry for a ticket only while a claim holds that ticket's lock, so a node that has served many tickets carries no lock for the ones it finished. Bound tests: `concurrent_claims_grant_exactly_one_node`, `racing_claims_on_one_handler_bind_exactly_one_node`, `claim_locks_are_reclaimed_after_claims_complete`, `entries_disappear_after_each_claim_completes`, `contention_never_yields_two_locks_for_one_ticket` <!-- invariant: AUTH-005 -->

### Entitlement Lifecycle Matrix

`exhausted` is a derived predicate (`use_count >= max_uses`), not a `TicketStatus` variant. The exhaustion-vs-expiry rule (AUTH-004): exhaustion gates new claims only; expiry additionally cascades into grant revocation. The `restart` column restores state by event replay (§ "Whitelist and Trust Persistence"; `rebuild_blob_share_index` in `packages/backend/src/services/share_service/sync_registration.rs`).

| State       | `claim`                                                                                                                                 | `sweep-tick`                                                                                                                                                                                                            | `restart`                                                                   | `grant-lookup`                                                       |
| ----------- | --------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------- | -------------------------------------------------------------------- |
| `pending`   | First claim binds the grantee and emits a grant for the binding winner — `claim_security.rs`, `entitlement_tests.rs`                    | An unbound row waits for its link deadline, which only reads as expired; a bound row's lapsed `ExpiresAfter` cascades once — `api_grants::bound_pending_entitlement_past_access_window_cascades_once`, `api_invites.rs` | Rebuilt verbatim by replay — `api_authorization.rs`, `entitlement_tests.rs` | No grant exists, so the blob is denied — `blob_auth_security.rs`     |
| `claimed`   | A claim by another node is rejected (AUTH-002); the bound grantee rejoins — `claim_security.rs`, `api_authorization.rs`                 | Nothing until the deadline; then the expiry cascade — `api_grants.rs`                                                                                                                                                   | Grant and whitelist rebuilt from events — `api_authorization.rs`            | Allowed while the projected grant survives — `blob_auth_security.rs` |
| `exhausted` | An unbound node is denied at the policy gate (AUTH-004); the bound grantee's rejoin passes uncapped (CONFORM-003) — `claim_security.rs` | Nothing: exhaustion is not expiry (AUTH-004) — `domain::ticket_policy::tests`                                                                                                                                           | `use_count` survives replay, still exhausted — `entitlement_tests.rs`       | Existing grants stay valid — `blob_auth_security.rs`                 |
| `expired`   | Denied (AUTH-001) — `claim_security.rs`, `join_pipeline_tests.rs`                                                                       | An elapsed access deadline is swept and its grants revoked; a lapsed link writes nothing — `api_grants.rs`                                                                                                              | Replayed as `expired`, grants stay revoked — `api_authorization.rs`         | Denied once the sweep revoked the grant — `api_grants.rs`            |
| `revoked`   | Denied (AUTH-001) — `api_authorization.rs`, `e2e_sync.rs`                                                                               | Owner-driven; the sweep enforces the pending grant revocations — `api_grants.rs`                                                                                                                                        | `Revoked` and `GrantRevoked` survive replay — `api_authorization.rs`        | Denied — the grant was revoked with it — `api_grants.rs`             |

## § Self-Join Rejection

<!-- Informed by: [User-story-108] -->

- **JOIN-001 (MUST).** `POST /api/invites/redeem` with an invite string whose source nodes include this node answers `400 Bad Request` with an error naming the self-join — a node never joins a Space it already owns through its own invite. Enforcing test: `packages/backend/tests/api_invites.rs::redeem_own_invite_returns_bad_request`. <!-- invariant: JOIN-001 -->

Self-join rejection is the check named by the AUTH-014 order of checks below. A consumer re-joining through an already-bound ticket is a re-join, not a self-join, and the remote path (an invite with no local ticket) rejects the same way — both are UNBOUND (no test covers either).

## § Entitlement Security Properties

<!-- Informed by: spdd/analysis/03-connection-security-design.md -->

| Property               | Guarantee                                                                                                                     |
| ---------------------- | ----------------------------------------------------------------------------------------------------------------------------- |
| Node binding           | Entitlement binds to exactly one nodeId on first claim                                                                        |
| Claim atomicity        | Concurrent claims for one issued ticket serialize; only the binding winner gets a grant                                       |
| Replay resistance      | Same nodeId can rejoin (within max_uses); different nodeId cannot reuse                                                       |
| Independent revocation | Each entitlement can be revoked individually                                                                                  |
| Cascade revocation     | Revoking a ticket cascades to all its entitlements                                                                            |
| Transport independence | Raw ticket duplication is harmless — authorization requires a valid entitlement                                               |
| Cedar policy scoping   | Each entitlement carries its own Cedar policy, evaluated per-join                                                             |
| Ticket policy gating   | The issued ticket's own policy gates every claim on both entry points, judged against the projected consumer count (AUTH-019) |
| Ticket binding         | Entitlement is verified to belong to the ticket being joined                                                                  |

- **AUTH-014.** Redeeming a local invite MUST reject, with `403 entitlement does not belong to this ticket`, any ticket record whose space differs from the invite's `spaceId` — whether the record was resolved by the rebuilt ticket string or through the invite's entitlement — before any ticket-status, Cedar or self-join check. Bound tests: `share_join_rejects_entitlement_from_different_ticket`, `share_join_rejects_entitlement_from_different_space_when_ticket_string_differs` (`packages/backend/tests/api_authorization.rs`), `step1_rejects_entitlement_fallback_for_another_space` (`packages/backend/tests/join_pipeline_tests.rs`). <!-- invariant: AUTH-014 -->

## § Peer Revocation

<!-- Informed by: [User-story-12], [User-story-6] -->

When a peer is revoked via `POST /api/peers/revoke`:

- Peer grant removal is represented by `PeerEvent::GrantRevoked` and `PeerEvent::AllGrantsRevoked`
- Per-space trust removal is represented by `TrustEvent::SpaceTrustRevoked` on `trust:{peer}:{us}`, one event per affected share — emitted only where this node holds that row, i.e. where it joined the peer's Space as a grantee (AUTH-041). On a Space this node owns the event is not emitted, because no such row exists there
- Whitelist removal is represented by `PeerEvent::WhitelistRevoked`
- The re-share edges this node issued toward the peer for the affected Spaces are revoked with `EdgeEvent::EdgeRevoked` in the same append as the grant events (AUTH-043)
- Any active read-sync tasks for shares previously granted to the peer are stopped
- The peer is removed from the in-memory `AuthHook` whitelist
- In Strict mode its tracked connections are closed; in Open mode the connection stays up and only the grants are gone (AUTH-022)
- A `PeerRevoked` activity event is recorded

- **AUTH-041 (MUST).** A grant removal emits `TrustEvent::SpaceTrustRevoked` only on a trust row the revoking node itself holds — `trust:{provider}:{revoker}`, written when that node joined the Space as a grantee — and only for a Space that row still names. On a Space the node owns, a grant removal produces no trust event: no such row exists there, and the peer's trust in the owner lives on the peer's own node, which the owner cannot write. Bound tests: `events_for_grant_removal_joiner_side_emits_space_trust_revoked` and `events_for_grant_removal_owner_side_emits_no_space_trust_revoked` (`packages/backend/src/services/revocation_service.rs`). <!-- invariant: AUTH-041 -->

Bound tests: `revoke_peer_emits_its_event_set_without_a_trust_event_on_the_owner` (`packages/backend/tests/api_grants.rs`).

> Revocation is enforced here and not announced to the revoked side, which keeps its own trust row toward this node: § "Revocation Boundary" (AUTH-042).

## § Per-Share Peer Revocation

<!-- Informed by: [User-story-12], [User-story-6] -->

When a peer's access to a specific share is revoked via `POST /api/peers/revokeShare`:

- The peer's grant for that specific share is revoked through a peer event (`PeerEvent::GrantRevoked`)
- The re-share edges this node issued toward that peer for that Space are revoked in the same append (`EdgeEvent::EdgeRevoked`, AUTH-043)
- The read-sync task for the revoked share is stopped (`SyncEvent::ReadSyncStopped`)
- The peer's trust grant for that share is revoked through a trust event (`TrustEvent::SpaceTrustRevoked`) **when this node holds the peer's trust row** — i.e. when this node joined that Space as a grantee (AUTH-041). Trust is keyed by Space, so the event fires whenever that share's grant is removed rather than only when the peer's last grant goes, and the peer's grants and trust on other shares are untouched. A node that owns the share holds no such row and emits no trust event
- If no other projected grants remain for that peer, `PeerEvent::WhitelistRevoked` additionally removes the peer from the auth whitelist

Bound tests: `peer_share_revoke_removes_share_grant_only`, `revoke_share_drops_the_provider_from_trusted_discovery`, `revoke_peer_share_stops_sync_task`, `revoke_peer_share_emits_its_event_set` (`packages/backend/tests/api_grants.rs`).

> Revocation is not announced to the revoked side, and it does not recall what that side already holds: § "Revocation Boundary" (AUTH-042) states what each side observes.

## § Revocation Boundary

<!-- Informed by: [User-story-503] -->

Revocation is decided and enforced on the revoking node, per request. In this tree it is also never announced to the revoked side — a property of the implementation, not a rule — so the two directions behave differently, and the difference is part of the contract rather than a gap to be rediscovered.

- **AUTH-042 (MUST).** Revocation is enforced by the revoking node alone, per request, independently of any signal reaching the revoked peer. Not transmitting it is a property of the current implementation, not a prohibition: no protocol in this tree carries a trust event, and `TrustEvent::SpaceTrustRevoked` is appended to the revoking node's own event store only. Nothing forbids a future notice channel; the statement only says enforcement does not depend on one. The revoked peer's own trust row toward the revoker survives, so it keeps offering the revoker as a provider and every fetch is refused per request by `blob_auth` (`DenyNoGrant`, AUTH-007); the peer retries until the retry ledger parks it. What that peer observes is a content-fetch failure — one `ConflictKind::ContentFetchFailed` per path plus a `SyncState::Error` carrying the cause — never a revocation notice, so its operator sees a failed folder rather than "you were revoked". **Enforcement and courtesy are separate statements.** A refusal is decided server-side, per request, by `blob_auth`, and holds whether or not the revoked peer cooperates; the peer learning of the revocation at its next attempt is a consequence of that decision, not the mechanism, and no part of this contract depends on the revoked side behaving well. Three places do not hold yet and are not claimed here: metadata keeps replicating to a revoked peer because docs sync has no per-Space admission gate (AUTH-031, TRUST-006); there is no inbound rate limit or connection cap, so a hostile peer can keep spending our CPU on refused requests; and blob authorization is per content hash rather than per Space (AUTH-007), so a peer that still holds a grant on another Space can fetch a hash present in both. In the target protocol the equivalent signal is a capability-window refresh refused because the capability or an ancestor is denied (P-CAP-16), which ends the grant at once and keeps the revoked side in contact by construction (P-CAP-15, P-CAP-25) — that mechanism, not a notice channel, is how the question is closed, which is why this contract does not rely on a notice channel. Bound test: `revoked_peer_sees_the_fetch_failure_and_keeps_trusting_the_owner` (`packages/backend/tests/revocation_transport.rs`). <!-- invariant: AUTH-042 -->

## § Ticket Revocation Cascade

<!-- Informed by: [User-story-12], [User-story-6] -->

When a ticket is revoked via `POST /api/tickets/revoke`:

- Entitlements associated with the ticket are revoked through ticket events
- Peer grants that were created via those entitlements are identified from projections and revoked through peer events
- The re-share edges this node issued toward those grantees for the affected Spaces are revoked in the same append (`EdgeEvent::EdgeRevoked`, AUTH-043)
- For each affected grant's share, the read-sync task on this node is stopped (node-local operation; does not affect remote peers' sync tasks)
- If a peer has no remaining projected grants after cascade removal, `PeerEvent::WhitelistRevoked` removes that peer from projected access state on this node. No trust event accompanies it: this path runs on the Space's owner, which holds no trust row for the peer (AUTH-041)

Bound tests: `ticket_revoke_emits_its_event_set` (`packages/backend/tests/api_grants.rs`).

> **Note**: Revocation does not terminate a live connection in Open mode (AUTH-022): the peer keeps the connection and what it already synced, and every new fetch is refused by the grant check. Strict mode additionally closes the revoked peer's tracked connections.

## § Peer Grant Updates

<!-- Informed by: [User-story-12] -->

A peer's grant capability can be updated (e.g., Read -> Write or Write -> Read) via `POST /api/peers/grant`. The update is appended as a peer event and materialized into `peer_state_cache` and grant projections.

## § Peer Labels

<!-- Informed by: [User-story-499] -->

The name a device is shown under is chosen by the operator of the observing node and is **local to that node**. It is not a self-declared name: nothing about it travels on the wire, and a peer can neither read nor set the label another node gives it. The label therefore lives in the local event log only — `PeerEvent::Labelled { label: Option<String> }` on the device's `peer:<node_id>` stream, materialized into `PeerAccessState.label` — which gives replay, projection rebuild and compaction for free and needs no SQL migration, because `PeerAccessState` is stored as `state_json`.

- **PEERLABEL-001 (MUST).** `POST /api/peers/label` with `{ peerId, label }` stores the label and returns `{ peerId, displayName }`; `label: null` clears it. The stored value is trimmed, and a label that is empty after trimming, longer than 64 characters, or carrying a control character is refused with `400` and leaves the stored label unchanged. The bound counts characters, not bytes. <!-- invariant: PEERLABEL-001 -->
- **PEERLABEL-002 (MUST).** `GET /api/peers` and `GET /api/sharePeers` report the label as `displayName`. The field is omitted when no label is set, so a client distinguishes "unnamed" from an empty name. <!-- invariant: PEERLABEL-002 -->
- **PEERLABEL-003 (MUST).** One label per device, not per share: the stream is keyed by node id alone, so renaming a device renames it everywhere it appears. <!-- invariant: PEERLABEL-003 -->
- **PEERLABEL-004 (MUST).** The label outlives the grants that created the device. Revoking a device's last grant hides it from both listings — they enumerate peers with an active grant — but the label stays on the stream, so re-granting the same node id restores the name with no re-entry. Labels are never garbage-collected on revoke. <!-- invariant: PEERLABEL-004 -->

Bound tests: `packages/backend/tests/api_peers.rs` § `peer_label_round_trips_through_both_listings`, § `peer_label_clear_removes_the_field`, § `peer_label_rejects_an_overlong_or_control_character_label`, § `peer_label_outlives_the_grant_and_returns_after_a_regrant`; `packages/backend/tests/projection_cache_tests.rs` § `peer_label_survives_a_projection_rebuild`.

## § Periodic Authorization Enforcement

<!-- Informed by: [User-story-6], [User-story-9], [User-story-12] -->

A background task enforces continuous authorization using a **deadline-aware** approach:

- The enforcement loop sleeps until the **next entitlement expiry deadline** rather than polling at a fixed interval.
- When a new entitlement with an expiry is created, the loop is woken immediately via a `Notify` signal to recalculate the next deadline.
- A configurable **fallback sweep interval** (`AUTH_ENFORCEMENT_INTERVAL_SECS`, default 10s) ensures enforcement runs at least that often, guarding against clock drift or missed notifications.

On each enforcement cycle:

1. **Entitlement expiry**: every entitlement that still serves a grantee — `claimed`, or `pending` with a bound `grantee_node_id` — is re-judged against its Cedar policy at `currentTimestamp`, so a temporal constraint (`ExpiresAfter`) ends a partially used multi-use grant even though that deadline never lands in `expires_at`; an entitlement past an explicit `expires_at` is expired from the projection alone. Expired entitlements are represented as expired/revoked by ticket events. Use-count exhaustion is not expiry (AUTH-004): it gates new claims only and never cascades into grant revocation, so an active sync keeps running until the grant's own deadline or an explicit revocation.
2. **Grant cascade**: Peer grants linked to newly expired entitlements are identified from projections and removed through peer events, together with the re-share edges this node issued toward those grantees for the same Spaces (AUTH-043).
3. **Sync task cleanup**: Read-sync tasks for affected shares are stopped (node-local; does not affect remote peers).
4. **Whitelist cleanup**: Peers with no remaining projected grants are removed from the AuthHook whitelist in strict mode.
5. **Activity logging**: An `EntitlementExpired` activity event is recorded for each expired entitlement.

- **AUTH-011.** Each entitlement expiry MUST be processed exactly once: the cycle that cascades it appends a `TicketEvent::EntitlementExpired` marker to the ticket stream and records the activity event only after that marker is persisted, and every later cycle MUST skip a marked entitlement entirely — no log line, no activity event, no cascade work. Bound tests: `expiry_cascade_runs_once_per_entitlement`, `claimed_entitlement_past_access_window_cascades_once` and `bound_pending_entitlement_past_access_window_cascades_once` (`packages/backend/tests/api_grants.rs`). <!-- invariant: AUTH-011 -->
- **AUTH-012.** The terminal marker MUST be derived from the event log, so it survives a projection rebuild: a sweep after `rebuild_projection_caches()` stays quiet and the projected entitlement keeps `Expired` with its expiry processed. Bound test: `expiry_terminal_marker_survives_projection_rebuild` (`packages/backend/tests/api_grants.rs`). <!-- invariant: AUTH-012 -->
- **AUTH-013.** The deadline-aware wake schedule MUST only consider deadlines in the future (`next_entitlement_expiry`); a spent redemption deadline MUST NOT wake the loop — only a claimed entitlement can still carry one (a pending one projects as `expired`) and the fallback sweep covers it. This keeps the loop from busy-spinning on a deadline no sweep can clear. Bound tests: `next_entitlement_expiry_skips_spent_claimed_deadlines` and `next_entitlement_expiry_tracks_pending_deadline` (`packages/backend/tests/projection_cache_tests.rs`). <!-- invariant: AUTH-013 -->
- **AUTH-022 (MUST NOT).** Revoking a peer — directly, for one share, or through a ticket/entitlement cascade — MUST NOT close its live transport connections in Open mode. Grant removal is the enforcement boundary there: every new blob request is refused (AUTH-007), so content the peer never fetched is never served to it. What it keeps is its connection, the bytes it already replicated, and the namespace key it obtained when it joined — that key cannot be recalled, so file entries published later still replicate into its replica even though their bytes do not. The transport boundary belongs to Strict mode, where `AuthHook::disconnect_peer` closes the peer's tracked connections and the same call is a no-op in Open mode. The connection registry is diagnostic in both modes — `AuthHook::live_connections` reports a peer's selected path, which `/api/sharePeers` exposes — and enforcement-only in Strict mode; departed peers whose weak handles have all dropped are pruned from the registry so ephemeral connections in Open mode cannot grow it without bound. <!-- invariant: AUTH-022 -->
  - Bound tests: `open_mode_revocation_keeps_the_live_connection` (in Open mode the connection is still up 1 s after the revocation and `disconnect_peer` closes nothing), `strict_mode_revocation_closes_the_live_connection` (the peer observes the close within 5 s), and `departed_peers_are_pruned_from_the_connection_registry` in `packages/backend/tests/auth_hook.rs`, plus `revoked_peer_in_open_mode_keeps_its_connection_and_new_fetch_is_denied` (`packages/backend/tests/revocation_transport.rs`) on real endpoints: a joined peer, revoked, keeps its connection while a blob published after the revocation is refused and never reaches its store.

This ensures that time-limited access (via `ExpiresAfter` constraints) is automatically revoked within seconds of expiry without manual intervention.

## § Sync-Loop Pre-Cycle Authorization Check

<!-- Informed by: [User-story-6] Phase 2 -->

In addition to the periodic enforcement background task, each **read-sync loop** performs a pre-cycle authorization check before downloading content:

- Before each sync cycle, `is_share_still_authorized()` re-evaluates the Cedar policy for the share's entitlement with `currentTimestamp`.
- Results are **cached with a 30-second TTL** to avoid redundant Cedar evaluations on every cycle. The cache stores the last evaluation result and timestamp; if the cached result is within TTL and was `true`, the check is skipped.
- If the policy denies access (e.g., `ExpiresAfter` elapsed, or a time-window constraint no longer matches), the sync task stops itself gracefully.
- This provides a **secondary enforcement layer** that catches time-based denials even if the periodic enforcement loop hasn't fired yet — the sync loop itself will refuse to proceed.

The TTL cache balances responsiveness (worst-case 30s delay before denial takes effect in the sync loop) against Cedar evaluation overhead (which involves SQLite lookups for entitlement state and policy text).

## § Defence-in-Depth Layers

<!-- Informed by: spdd/analysis/03-connection-security-design.md, spdd/analysis/08-ticket-architecture-design.md -->

Authorization uses multiple independent layers:

1. **TLS identity**: Cryptographic peer authentication (iroh built-in)
2. **AuthHook whitelist**: In-memory allowlist checked after every handshake in strict mode
3. **Peer grant projection**: Event-sourced per-share, per-peer capability records
4. **Cedar policy evaluation**: Declarative constraint checking at join time
5. **Entitlement binding**: Per-claim node binding prevents unauthorized reuse

## § Space Control Plane

<!-- Informed by: spdd/prompt/GH-374-202612090145-[Canvas]-rung-3b-production-mount.md -->

The `/kinhive/space/0` control plane mounts one request, `WindowRenew`, in the production router. Its proof is an owned capability window, verified before any handler runs; its app-side stores are a deny snapshot rebuilt before the router accepts and a per-grant issuance record. The byte plane is unchanged: its target rule is observed as a shadow beside the projected-grant gate, never in place of it.

- **AUTH-044 (MUST).** Every `/kinhive/space/0` control stream carries an owned window first. It verifies (certificate to `K`, grant, epoch, holder = TLS peer, interval with skew, line shape, deny inputs, required right) before any handler runs or any payload byte leaves. A control connection is demand-scoped and `AuthHook` manages the ALPN, so a window never bypasses the transport gate. The five production values are read from `AppConfig`. Bound tests: `refused_window_reaches_no_handler_and_sends_no_payload`, `strict_mode_rejects_a_non_whitelisted_window_holder`, `idle_control_connection_closes_at_the_strike_limit`, `claim_response_carries_the_window_and_old_joiners_ignore_it`, `space_accept_config_is_built_from_app_config`. <!-- invariant: AUTH-044 -->
- **AUTH-045 (MUST).** An operation no implemented variant consumes is refused with `OperationNotImplemented`; a verified right is never stored as session authority beyond the request it admitted. Only a node holding a Space's signing material serves `WindowRenew`. Bound test: `renewal_on_a_non_issuing_node_is_not_implemented`. <!-- invariant: AUTH-045 -->
- **AUTH-046 (MUST).** Renewal issues at most one line set per `(grant_id, epoch, cycle)`, only to the grant's holder, and never for a revoked grant, a stale epoch or a closed line; neither the grant nor the line reopens. Bound tests: `renewal_is_idempotent_per_grant_epoch_cycle`, `renewal_returns_the_whole_line_set`, `closed_line_is_never_renewed`, `expired_window_is_not_renewable`, `unknown_line_is_refused_like_a_bad_proof`, `holder_renews_at_two_thirds_with_jitter`, `grant_removal_denies_the_grant_in_the_same_batch`, `grant_creation_mints_cycle_zero_once`. <!-- invariant: AUTH-046 -->
- **AUTH-047 (MUST).** The byte-plane shadow computes the target rule beside the projected-grant gate, records security disagreements and expected divergences with their input label, and never alters the gate's outcome. A gate store error is a fault, counted apart. The record is a bounded in-memory ring exposed as the diagnostics bundle's `space_shadow` member. Bound tests: `shadow_never_changes_the_gate_outcome`, `shadow_classifies_a_denied_holder_as_a_security_disagreement`, `shadow_classifies_a_non_grant_holder_as_an_expected_divergence_no_projection`, `space_shadow_member_is_bounded`. <!-- invariant: AUTH-047 -->
- **AUTH-048 (MUST).** A frozen receipt is admitted only to the coverage exchange's admission predicate, verified offline against the expected `(K, R)` this node holds; a node holding no such publication admits nothing. It is never presented on the byte plane and no request carries one. Bound tests: `node_without_the_publication_admits_no_receipt`, `receipt_is_refused_at_dispatch`, `admit_coverage_accepts_the_expected_space_and_root`, `admit_coverage_refuses_a_foreign_root`. <!-- invariant: AUTH-048 -->
- **AUTH-049 (MUST).** A write scope is a bounded set of entries: a plain canonical path prefix of at most 1024 bytes, or a `u16` depth plus a 32-byte chain hash that covers the subtree rooted at exactly that path; a window carries at most 64 entries in at most 4096 postcard bytes, and a whole-Space scope is the depth-0 entry. Bound tests: `scope_over_64_entries_or_4096_bytes_is_rejected_before_allocation`, `plain_entry_over_1024_bytes_is_rejected`, `plain_prefix_matches_on_component_boundary_only`, `hashed_entry_covers_exactly_its_subtree`, `depth_zero_entry_covers_the_whole_space`, `grant_record_keeps_the_plaintext_scope_once`. <!-- invariant: AUTH-049 -->
- **AUTH-050 (MUST).** A grant carries `grant_id` and `epoch`; revoking a grant is one deny entry by `grant_id`, and a window whose epoch is not the grant's current epoch is refused. The deny snapshot carries each live grant's epoch, is rebuilt before the router accepts, and every grant-removal path appends the grant's closed event in the same batch. A denied grant covers every line it issued. Bound tests: `stale_epoch_is_refused`, `unknown_grant_is_refused`, `revoked_grant_denies_every_line`, `revoked_grant_entry_is_pruned_after_its_last_window_expires`, `grant_epoch_is_carried_by_the_snapshot`, `deny_snapshot_rebuild_failure_refuses_startup`. <!-- invariant: AUTH-050 -->
- **AUTH-051 (MUST).** `Head` requires Fetch and `KeyRelease` requires Read; a non-owner node verifies a window against the revoked grant ids of its newest held head (the grant-epoch check is the issuing node's alone). Bound tests: `head_requires_fetch`, `key_release_requires_read`, `provider_refuses_a_window_revoked_in_its_head`. <!-- invariant: AUTH-051 -->
- **AUTH-054 (MUST).** For hashes referenced only by owned v2 Spaces the R6 rule is authoritative: serve when this node's serving toggle is on for a Space referencing the hash, unless the requester is on the byte-plane deny register of the newest head this node holds; no projected peer grant is checked. Bound test: `v2_hash_is_refused_to_a_requester_in_the_head_deny_register`. <!-- invariant: AUTH-054 -->

## § Key Service

<!-- Informed by: spdd/prompt/GH-451-202612140115-[Canvas]-rung-4-manifest-log-and-key-service.md -->

**AUTH-052 (MUST).** A Fetch-only holder receives no key material; a Read holder receives the current key epoch only (the epoch the newest signed head names); the Space secret leaves no node. Bound tests: `fetch_only_holder_receives_no_key_material`, `reader_receives_only_the_current_epoch`, `revoked_reader_cannot_release_the_rotated_epoch`. <!-- invariant: AUTH-052 -->

**AUTH-053 (MUST).** Removing a Read grant of an owned v2 Space rotates the key epoch in the same batch; the revoked holder cannot decrypt a page sequenced after it. Bound tests: `read_revocation_rotates_in_the_same_batch`, `revoked_reader_cannot_decrypt_after_rotation`. <!-- invariant: AUTH-053 -->

## § Directional Trust Model

<!-- Informed by: [User-story-18], spdd/analysis/GGQPA-XXX-202605091500-[Analysis]-bilateral-trust-and-sharing-primitives.md -->

Trust is **directional, not bilateral**. Each peer independently controls who can discover them and access their content, per-space.

### Trust Grant

A `TrustGrant` represents capabilities that a granter has issued to a grantee for a specific space:

- **`can_discover`**: Grantee can learn about granter's existence on this space
- **`can_sync_from`**: Grantee can download content from granter for this space

### Discovery Rule

Carol discovers Bob on Space X when:

1. Bob has issued a trust grant with `can_discover: true` for Carol on Space X
2. Bob holds content for Space X

- **TRUST-006 (MUST).** A peer is never discoverable unless it granted discoverability itself: only a `can_discover` grant from that peer to the observer, naming that Space, makes it discoverable there. No third party can reveal a peer's existence. **Not met:** the second sentence does not hold on the wire; the channels that carry a peer's identity outside its own grants are named in AUTH-031 and its blockers (#304, docs-sync admission, the Space's gossip topic). <!-- invariant: TRUST-006 -->

### Event-Sourced State

Trust state is event-sourced via `TrustEvent` variants (`SpaceTrustGranted`, `SpaceTrustUpdated`, `SpaceTrustRevoked`) through the standard `emit_strict` pipeline. The `TrustReducer` folds events into `TrustState` — a per-space capability map. Trust projections are cached in `trust_state_cache` and rebuilt at startup.

### Trust Grant Lifecycle

- **On share join**: When a peer joins a share, `SpaceTrustGranted` events are emitted for each provider+space pair. The provider is the granter, the joiner is the grantee. Default capabilities: `can_discover: true, can_sync_from: true`.
- **On peer revocation**: `SpaceTrustRevoked` events are emitted for each affected share alongside the existing grant revocation events, on a node that holds the provider's trust row; on the Space's owner no such row exists, so no trust event is emitted there (AUTH-041).
- **Manual trust**: A user can grant trust to a peer directly, naming one Space (without any active share relationship). This enables "trusted contacts" — a grant can name a Space this node does not hold yet and resolves for exactly that Space like any other grant.
- **API**: The `/api/peers` response includes per-space `trustGrants` for each peer.

### Per-Space Independence

Trust for Space X does **not** imply trust for Space Y. Each space has independent trust grants.

A grant names exactly one Space, and no capability is ever evaluated over a set that can grow without a new event: `TrustState::effective_caps` resolves the grant made for the Space the operation names and unions in nothing else. A `spaceId` of `"*"` is not a grant — `POST /api/trust/grant` answers `400` for it (TRUST-005), and the reducer ignores a grant event that carries it, so a wildcard written by an older node resolves nothing and disappears from `GET /api/trust/grants` and `GET /api/trust/discoverable` at the next projection rebuild.

Two mechanisms cover the use cases the retired wildcard form was written for:

- **Bundle grants** ([Story 307](https://github.com/kinhive/kinhive/issues/307)): granting a peer access to every Space held _now_ emits one explicit grant per Space — each visible and revocable on its own — and a per-peer "include in new Spaces" toggle emits a per-Space grant when a Space is created. The set cannot grow without a new event.
- **Offered-Space catalog** ([Story 308](https://github.com/kinhive/kinhive/issues/308)): the grantee side lists the Spaces offered to it and can opt in, per peer, to accepting new offers; the opt-in widens nothing on its own.

## § Trust API Contract

<!-- Informed by: [User-story-108] -->

The trust surface is six owner-authority routes (OPAUTH-001): `POST /api/trust/grant`, `DELETE /api/trust/grant`, `GET /api/trust/grants`, `GET /api/trust/discoverable`, `GET /api/trust/peers` and `POST /api/trust/new-space-default`. All of them manage or report the grants of § "Directional Trust Model".

- **TRUST-001 (MUST).** `POST /api/trust/grant` takes exactly one of two forms: `spaceId` names one Space, `spaceIds` names a list confirmed as one bundle (TRUST-007). Sending both or neither answers `400`. The single form creates the grant for (grantee, space) or updates its capabilities in place; a repeat POST for the same pair changes the existing grant, grants for different spaces of one peer stay independent, and an empty `granteeNodeId` or `spaceId` answers `400`. Both forms answer `200` with `{ok, bundleId, spaceIds, grantsCreated, grantsUpdated}`, where `spaceIds` echoes the confirmed list in request order and the two counts report the edges that did not exist before and those that were re-granted. Enforcing tests: `packages/backend/tests/api_trust.rs` (`trust_grant_creates_and_lists`, `trust_grant_update_changes_caps`, `trust_grant_validation_rejects_empty_fields`, `trust_multiple_spaces_per_peer`, `bundle_grant_creates_one_edge_per_space_and_reports_the_count`, `bundle_grant_refuses_the_whole_request_and_writes_nothing`). <!-- invariant: TRUST-001 -->
- **TRUST-002 (MUST).** `DELETE /api/trust/grant` takes exactly one of `spaceId` (revoke one edge) or `bundleId` (revoke every edge that bundle created for that grantee); sending both or neither answers `400`. It answers `200` with `{ok, revoked, revokedCount}`; a pair, or a bundle, with no grant answers `200` with `revoked:false` and `revokedCount: 0`, and a single-edge revoke leaves the other edges of the same bundle untouched. Enforcing tests: `packages/backend/tests/api_trust.rs` (`trust_revoke_removes_grant`, `trust_revoke_nonexistent_returns_false`, `revoking_one_edge_leaves_the_bundle_siblings_intact`, `revoking_a_bundle_removes_exactly_the_edges_it_created`). <!-- invariant: TRUST-002 -->
- **TRUST-003 (MUST).** `GET /api/trust/grants` answers `200` with exactly this node's outgoing grants — one row per (grantee, space) carrying the two capability flags (`canDiscover`, `canSyncFrom`) and the `bundleId` that issued the edge, or `null` for an edge granted on its own. <!-- invariant: TRUST-003 -->
  - Bound tests: `packages/backend/tests/api_trust.rs` (`trust_grant_creates_and_lists`, `trust_multiple_spaces_per_peer`, `bundle_grant_creates_one_edge_per_space_and_reports_the_count`).
- **TRUST-004 (MUST).** `GET /api/trust/discoverable` answers `200` with the grants other peers have issued to this node where `canDiscover` is set — one row per (granter, space) carrying `canSyncFrom`. Enforcing test: `packages/backend/tests/api_trust.rs::discoverable_lists_inbound_can_discover_grants`. <!-- invariant: TRUST-004 -->
- **TRUST-005 (MUST).** A trust grant names exactly one Space: `spaceId` is a single Space identifier, and a wildcard (`"*"`) is not a grant. A capability check resolves the grant for the Space the operation names and never unions in a grant made for another Space; `POST /api/trust/grant` with `spaceId: "*"` answers `400`, the same key inside a `spaceIds` list refuses the whole request (TRUST-007), and the reducer ignores a grant or bundle event that names it, so a wildcard written by an older node never reaches `GET /api/trust/discoverable`. Enforcing tests: `packages/backend/tests/api_trust.rs` (`trust_grant_rejects_wildcard_space`, `discoverable_never_lists_a_wildcard_grant`, `bundle_grant_refuses_the_whole_request_and_writes_nothing`), `packages/backend/tests/reducer_tests.rs` (`effective_caps_are_exact_space`, `effective_caps_never_resolve_the_wildcard_key`, `wildcard_grant_and_update_events_are_ignored`, `a_wildcard_event_leaves_exact_grants_untouched`), `packages/backend/src/domain/trust_reducer.rs` (`bundle_event_for_the_wildcard_is_ignored`).
  <!-- invariant: TRUST-005 -->
- **TRUST-007 (MUST).** A bundle is not a stored object with its own identity: confirming one emits one `BundleTrustGranted` event per Space, each carrying the bundle id and the exact Space list the owner confirmed, so the recorded scope cannot differ from what was displayed. The bundle id is held on the per-edge trust state beside the capabilities, so access is decided per edge: revoking one edge revokes that Space only, a `bundleId` revoke removes exactly the edges that bundle created, and a capability update keeps the edge in its bundle. A request is all-or-nothing: one entry that is empty, `"*"`, duplicated or not a Space this node holds refuses the whole request with `400` before anything is written. Enforcing tests: `packages/backend/tests/api_trust.rs` (`bundle_grant_creates_one_edge_per_space_and_reports_the_count`, `bundle_grant_refuses_the_whole_request_and_writes_nothing`, `revoking_one_edge_leaves_the_bundle_siblings_intact`, `revoking_a_bundle_removes_exactly_the_edges_it_created`), `packages/backend/src/domain/trust_reducer.rs` (`bundle_event_records_the_bundle_id_and_the_confirmed_list`, `update_keeps_the_bundle_id_of_the_edge`). <!-- invariant: TRUST-007 -->
- **TRUST-008 (MUST).** A per-peer creation-time default decides whether Spaces created later are granted to that peer: `POST /api/trust/new-space-default` with `{granteeNodeId, includeInNewSpaces}` stores it on the peer's trust stream, and creating a Space emits one read grant per toggled peer, bundled as `new-space:<space id>`, reporting those peers in the create response's `autoGrantedPeers`. The default outlives its edges: revoking the last edge does not clear it, and a stream whose only state is the default is not folded away. <!-- invariant: TRUST-008 -->
  - Bound tests: `packages/backend/tests/api_trust.rs` (`space_creation_grants_peers_whose_default_is_on`), `packages/backend/src/domain/trust_reducer.rs` (`new_space_default_sets_the_flag_and_survives_a_revoke`), `packages/backend/src/store/event_store.rs` (`trust_terminal_states`).
- **TRUST-009 (MUST).** `GET /api/trust/peers` answers `200` with one row per peer that has trust state — `{granteeNodeId, includeInNewSpaces, grants: [{spaceId, canDiscover, canSyncFrom, bundleId}]}` — including a peer whose only state is the creation-time default. Enforcing test: `packages/backend/tests/api_trust.rs` (`peer_trust_view_lists_spaces_bundle_and_the_creation_time_default`).
  <!-- invariant: TRUST-009 -->

## § Event Compaction

The append-only event log (`events`) and per-stream `snapshots` are compacted periodically or on demand to bound storage growth (Story 23).

- **Terminal streams** are eligible for full pre-snapshot deletion: ticket streams in `Revoked`/`Expired` state, peer streams with no active grants and no whitelist, and trust streams with an empty grants map.
- **Active streams** are compacted non-destructively by snapshot folding: when a stream's snapshot state is non-terminal and more than 200 events at or before `snapshot.last_sequence` are older than the retention window, those events are deleted and the snapshot becomes the replay baseline. Active streams below that volume are left untouched.
- Compaction deletes only events with `sequence <= snapshot.last_sequence` and `created_at` older than `EVENT_STREAM_RETENTION_DAYS` (default 90 days). Events newer than the retention window and all post-snapshot events are always preserved.
- Each compaction pass runs in a single SQLite transaction and is idempotent: re-running over already-compacted streams is a no-op.
- The snapshot always remains a valid replay baseline: reducers are pure `(State, Event) -> State`, so replaying from `(snapshot, events_after_snapshot)` produces the same state as a full replay.
- Compaction is triggered by an idle detector (no recent events and no recent API requests, plus an interval or event-count threshold) or manually via `POST /api/admin/compact`.
