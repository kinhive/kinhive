# Spec: Ticket Lifecycle

> Living specification — always reflects current expected behavior.
> Updated in the same PR that changes behavior.

## § Ticket Issuance

<!-- Informed by: spdd/analysis/08-ticket-architecture-design.md, [User-story-12], [User-story-32] -->

`POST /api/invites/create` creates an invite (and underlying ticket) for a Space:

1. The Space must exist (by `spaceId`)
2. An iroh `DocTicket` is generated internally via `doc.share(Read, RelayAndAddresses)`
3. A Cedar policy is generated from the ticket's constraints
4. A `TicketEvent::Issued` event is appended to the event log, then materialized into `ticket_state_cache`
5. A `TicketEvent::EntitlementCreated` event is appended for the invite's entitlement — always a fresh UUID with its own Cedar policy, never an entitlement an earlier call already returned
6. A `TicketIssued` activity event is recorded
7. A `SpaceInvite` string is returned (`kinhive1_<BASE32(JSON)>`) containing `space_id`, `entitlement_id`, and `source_nodes`

A Space has one ticket per doc+mode, so consecutive calls for the same `Pending` Space
reuse the ticket string (§ "Ticket Determinism and Conflict Handling") and append to that
ticket instead of issuing a new one. Each call still owns its own link: the ticket's
`max_uses` is raised in the same event batch (`TicketEvent::ConstraintsUpdated {
new_max_uses }`) to one claim per claimable entitlement, because the claim gate judges the
ticket policy against the number of consumer bindings (`specs/authorization.md` § "Entitlement Claim Flow").
Entitlements keep `max_uses: 1` so one link stays single-use,
and they inherit the ticket's window — the projection rebuilds an entitlement's expiry
from its ticket, so a link never outlives the ticket it belongs to. Reading existing links
back is `GET /api/invites/list`, never a side effect of issuing. Bound tests:
`api_tickets::create_invite_allocates_a_fresh_entitlement_per_call`,
`claim_security::three_invites_for_one_space_admit_three_distinct_nodes`,
`claim_security::invite_minted_after_a_claim_stays_claimable`.

Issued-ticket, entitlement, and consumer-binding reads come from event-log projections materialized in `ticket_state_cache`.

## § Invite Link Lifetime

<!-- Informed by: spdd/analysis/GH-355-202611101415-[Analysis]-invite-link-lifetime.md, [User-story-365] -->

An invite is redeemable until its own deadline, independent of how long the access it grants
lasts. `POST /api/invites/create` requires `linkTtlSecs` (integer ≥ 1): the issuer stores
`link_expires_at = createdAt (whole seconds) + linkTtlSecs` on the ticket's `Issued` event and on the
`EntitlementCreated` event of every invite minted on that ticket (both `#[serde(default)]`).
There is no server-side default link lifetime. Two create-time rejections, verbatim:

- `linkTtlSecs is required and must be a positive number of seconds` — the field is absent or
  `0`; nothing is issued.
- `invite link cannot outlive the access it grants` — `link_expires_at` falls after the effective
  access deadline (the earlier of `expiresAt` and an `expires_after` constraint). Equal deadlines
  are accepted, and a request with no access term has nothing to compare. Nothing is issued.

**TLC-004.** An unbound pending entitlement whose `link_expires_at` has passed projects as
`Expired` — it stays in the log as history, nothing is deleted or swept early — and a claim on it
is denied with `invite link expired`; no `EntitlementClaimed` is written. Once the entitlement is
bound, the link clock stops: a claimed or partially used entitlement ignores the link deadline and
its access runs to `expires_at`, or forever with no access term. Bound tests:
`protocol::entitlement_claim::tests::claim_after_link_deadline_is_denied`,
`protocol::entitlement_claim::tests::claim_before_link_deadline_survives_the_deadline_once_claimed`,
`protocol::entitlement_claim::tests::a_bound_multi_use_entitlement_keeps_its_access_after_the_link_lapses`,
`api_invites::invite_create_requires_a_positive_link_ttl`,
`api_invites::invite_create_rejects_a_link_outliving_its_access`,
`api_invites::a_second_invite_cannot_outlive_a_constraint_only_access_window`,
`join_pipeline_tests::step2_denies_a_lapsed_link_with_its_own_reason`,
`api_invites::a_second_invite_cannot_outlive_the_ticket_it_joins`,
`api_invites::invite_list_reports_a_lapsed_link_as_expired`,
`api_grants::lapsed_link_leaves_the_ticket_and_its_access_alone`. <!-- invariant: TLC-004 -->

`Issued` and `EntitlementCreated` events written before the field existed replay and claim
unchanged (absent ⇒ no link limit):
`domain::ticket_reducer::tests::issued_event_without_link_deadline_deserializes_from_old_payload`,
`protocol::entitlement_claim::tests::legacy_issued_event_without_link_deadline_claims_unchanged`.

The projected ticket carries the deadline of the invitation issued with it as the fallback for
entitlement rows that have none; a lapsed link never expires the ticket itself, because one
`Pending` ticket can carry several links with different deadlines. `GET /api/invites/list`
reports `linkExpiresAt` next to `expiresAt`, so a client can tell which clock ran out, plus two
per-row facts:

- `createdAt` is the envelope time of that entitlement's own `EntitlementCreated` event, not the
  ticket's creation time. Every invite on a shared ticket therefore reports its own creation, and
  a client can relate a row's link deadline to the invite that carries it.
- `bound` is true once the entitlement has a grantee. A partly used multi-use entitlement stays
  `Pending`, so `bound` is what separates a live grant from an unredeemed link; the share panel
  words the row's action by it — unbound `Revoke invite`, bound `Revoke access` — so revoking a
  bound row is never presented as discarding an unused invite. Bound tests:
  `projection_cache_tests::two_invites_on_one_ticket_project_their_own_event_times`,
  `api_invites::invite_list_reports_whether_each_invite_was_redeemed`.

Revoking an unclaimed link is `POST /api/entitlements/revoke` on its entitlement: it writes
`EntitlementRevoked` and touches no grant. Bound test:
`api_entitlements::revoking_a_pending_invite_leaves_other_grants_intact`.

## § Expired Pending Link Retention

<!-- Informed by: [User-story-361] -->

An invitation nobody acted on is kept for a retention window after its link clock runs out, then
dropped. The window is `INVITE_LINK_RETENTION_DAYS` (default 30 days) and is measured from the
entitlement's own deadline — `link_expires_at`, or `expires_at` for a link issued with no separate
redeem deadline. A record carrying neither clock (an `Issued` event written before invites had a
lifetime of their own) is never pruned: there is no window to measure.

A prune pass deletes a ticket's whole history — its event log, its snapshot and its
`ticket_state_cache` row, in one transaction — and only for a ticket that is still `Pending` whose
every entitlement is an untouched invitation past the window. An untouched invitation is one with
no grantee, no `Claimed` or `Revoked` status, and no terminal marker from the enforcement sweep;
the projected `Expired` status alone is not disqualifying, because for an unbound row it is derived
from the link clock rather than recorded. One live link keeps the whole ticket: a `Pending` ticket
can carry several links with different deadlines. A ticket a local join record points at keeps its
history, so a joined Space keeps its provenance.

**TLC-005.** The prune removes only pending invitations past the retention window, is idempotent,
never touches a claimed, revoked or swept record, and reports the rows it removed. Bound tests:
`invite_retention::prune_removes_only_pending_links_past_the_retention_window`,
`services::invite_retention::tests::the_link_clock_is_the_retention_clock`,
`services::invite_retention::tests::a_row_without_a_clock_is_never_prunable`.
`invite_retention::prune_keeps_claimed_and_revoked_records` proves claimed, revoked and swept rows
survive; `invite_retention::prune_is_idempotent` proves a second pass removes nothing;
`invite_retention::prune_reports_the_rows_it_removed` proves the counts match the rows deleted;
`invite_retention::prune_leaves_a_ticket_with_one_live_link_alone` and
`invite_retention::prune_skips_a_ticket_a_join_record_references` prove the two retention
exceptions. <!-- invariant: TLC-005 -->

The pass is observable: `prune_expired_pending_links` logs one `tracing::info!` with the ticket and
event counts when it removes anything, and the background loop records an `invite_links_pruned`
activity entry carrying both counts, which is the "when it last ran" surface. The sweep runs every
`INVITE_RETENTION_SWEEP_INTERVAL_SECS` (default 3600) and on demand through
`POST /api/admin/prune-invites`, which returns `{ ticketsPruned, eventsDeleted }`. Bound test:
`invite_retention::prune_records_an_activity_entry_with_its_counts`.

## § Invite String Format

<!-- Informed by: [User-story-32] -->

The API uses Space Invite strings as the user-facing sharing primitive: `kinhive1_<BASE32_NOPAD(JSON)>`.

**Structure**: `SpaceInvite { space_id, entitlement_id, source_nodes: [{ node_id, relay_url? }], link_expires_at? }`

`link_expires_at` is an optional RFC 3339 UTC deadline with second precision (`2026-11-11T14:30:00Z`).
It is display-only: the join form shows it before redeeming, and no issuer-side decision reads it —
the issuer's stored `link_expires_at` (`§ Invite Link Lifetime`) is the only one the claim gate
enforces. Older parsers ignore the field, a string written without it still parses, and the web
decoder (`packages/web/src/client/invite-meta.mts`) returns no deadline for either case.

**Issuance**: `POST /api/invites/create` returns the invite string in the `invite` field. The owner copies this single string to share with a joiner.

**Redemption**: `POST /api/invites/redeem` accepts the invite string in the `invite` field. The backend parses the invite, constructs a `DocTicket` internally from the `space_id` + `source_nodes`, claims the entitlement remotely, and runs the join pipeline.

**Wire protocol**: Only the raw DocTicket string is sent over the ALPN entitlement claim protocol. The invite format never leaves the HTTP API boundary. On successful claim, the owner's ALPN handler emits both `EntitlementClaimed` (marks entitlement grantee) and `ConsumerBound` (increments ticket use count) events.

## § Ticket Determinism and Conflict Handling

<!-- Informed by: spdd/analysis/03-connection-security-design.md, [User-story-13] -->

Iroh tickets are deterministic per doc+mode+node under stable network conditions. If a projected ticket for the same document already exists:

- If the existing ticket is `Pending`: the existing ticket is returned (no duplicate created) and a fresh entitlement is appended to it, with the ticket's `max_uses` raised to cover every claimable link (§ "Ticket Issuance"). If its effective access deadline (`expiresAt`, or `expires_after` anchored at the ticket's `created_at`) has already passed, the ticket is re-issued instead — `api_invites::a_pending_ticket_with_an_elapsed_constraint_window_is_reissued`
- If the existing ticket is `Claimed`: new entitlements are created and a `ReIssued` event transitions the ticket back to `Pending` — existing claimed entitlements are unaffected
- If the existing ticket is `Expired`: new entitlements are created and a `ReIssued` event transitions the ticket back to `Pending` with the re-share window — previously expired entitlements remain expired
- If the existing ticket is `Revoked`: return 409 Conflict ("revoked") — revocation is terminal and cannot be undone

## § Re-Issue State Transitions

<!-- Informed by: [User-story-13] -->

When a ticket is re-issued (from `Claimed`, `Expired`, or a `Pending` ticket whose effective access deadline has passed):

1. New entitlements are created with fresh UUIDs and independent Cedar policies, deriving their window (creation anchor, expiry, constraints) from the re-share window exactly as on first issuance
2. A `TicketEvent::ReIssued { additional_entitlements, window }` event is emitted, where `window { created_at, expires_at, constraints }` is the re-share window. When `window` is absent (events written before it existed), the original ticket window is kept and replay is unchanged
3. Corresponding `TicketEvent::EntitlementCreated` events are emitted for each new entitlement
4. The ticket transitions to `Pending` with the new entitlement count and its window resets to the re-share window: the `created_at` anchor moves to the re-share time (Cedar `ExpiresAfter` re-anchors) and `expires_at` becomes the new deadline
5. The claim cap follows the same window: `max_uses` becomes the cap the re-share window's constraints carry, and keeps the cap already in force when the window sets none (or the event has no window). Both views of the cap — the reducer's `TicketState::Pending { max_uses }` and the projected ticket's constraints — therefore read the same number, so a single-use re-share of a ticket whose cap an earlier extend raised to 3 spends the ticket on its first claim instead of leaving it `Pending` with an exhausted policy. Re-sharing never refunds a bound consumer (AUTH-019)
6. Existing claimed/expired entitlements are preserved — their bindings, status and windows are unchanged
7. A `TicketIssued` activity event is recorded (with "Re-issued" prefix)

The window reset is what makes a re-share after a passed redemption deadline produce claimable invitations: without it the projection rebuilds every new entitlement from the original `Issued` window and both the ticket and its fresh entitlements project as expired. Bound tests: `claim_security::reissued_invite_after_deadline_passes_is_claimable`, `claim_security::reissue_window_survives_projection_rebuild`. The cap reset is bound by `reducer_tests::re_issued_from_pending_adopts_the_window_max_uses`, `reducer_tests::re_issued_from_pending_keeps_max_uses_when_the_window_sets_none` and `claim_security::reissued_single_use_window_replaces_a_raised_cap`.

This enables the owner to invite new peers without revoking existing peers' access.

## § Ticket Statuses

<!-- Informed by: [User-story-12] -->

| Status    | Meaning                                                                                                       |
| --------- | ------------------------------------------------------------------------------------------------------------- |
| `Pending` | Active, can be used for joins                                                                                 |
| `Claimed` | At least one entitlement claimed, bound to a grantee                                                          |
| `Revoked` | Manually revoked by owner                                                                                     |
| `Expired` | Time-based constraint elapsed, or an unbound pending invite's link deadline passed (§ "Invite Link Lifetime") |

Use-count exhaustion is not a status and not expiry — it gates new claims only
and never cascades into grant revocation, while expiry additionally cascades
into grant revocation at the enforcement sweep (AUTH-004 in
`specs/authorization.md` § "Entitlement Claim Flow").

## § Ticket State Machine

<!-- Informed by: [User-story-12], [User-story-87], [User-story-107] -->

The event-sourced reducer (`packages/backend/src/domain/ticket_reducer.rs`) drives
`TicketState`: `Pending { use_count, max_uses, entitlement_count }`,
`Claimed { use_count, max_uses }`, `Revoked`, `Expired`. `ReIssued` is an event, not a
persisted status: it lands the ticket in `Pending` with the re-share window applied
(§ "Re-Issue State Transitions"), so the `ReIssued` row describes that post-event ticket.
Cells cite `file::test` (tests live in `packages/backend/tests/` unless the cell names
`domain::ticket_reducer`) or read `UNBOUND`. The `restart` column is the projection rebuild
from the ticket event log.

The transition graph below is the reducer's `reduce` match arms: every edge is an event that
changes state, and an event that appears in neither the graph nor the matrix is a no-op (or a
rejection, where the matrix says so).

```mermaid
stateDiagram-v2
    [*] --> Pending : Issued (N entitlements)

    Pending --> Claimed : ConsumerBound, use_count reaches max_uses
    Pending --> Pending : ConsumerBound, use_count below max_uses
    Pending --> Pending : EntitlementCreated / EntitlementClaimed / ConstraintsUpdated / ReIssued
    Pending --> Revoked : Revoked (cascade to entitlements)
    Pending --> Expired : Expired (expiry sweep)

    Claimed --> Revoked : Revoked (cascade to entitlements)
    Claimed --> Pending : ReIssued (fresh entitlements, use_count kept)
    Claimed --> Claimed : EntitlementClaimed / EntitlementRevoked / EntitlementExpired / ConsumerBound

    Expired --> Pending : ReIssued (fresh entitlements, re-share window)

    Revoked --> [*]

    note right of Expired
        EntitlementRevoked and EntitlementExpired are no-ops;
        any other event is InvalidTransition.
    end note
    note right of Revoked
        Terminal: every other event is a TerminalState error,
        except EntitlementRevoked/EntitlementExpired (no-op).
    end note
```

| State      | `claim`                                                                                                                                                                                                    | `re-issue`                                                                                                                                                                                                                                                                                                                                                                                            | `revoke`                                                                                                                                                                                                | `constraint update`                                                                                                                                                                 | `expiry sweep`                                                                                                                                                                         | `Space removal`                                                                                                | `restart`                                                                                                        |
| ---------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------- |
| `Pending`  | `ConsumerBound` increments `use_count`; at `max_uses` the ticket becomes `Claimed` — `reducer_tests::consumer_bound_transitions_to_claimed_at_max`, `join_pipeline_tests::step7_claims_ticket_at_max_uses` | adds entitlements, stays `Pending`; an elapsed access window re-issues instead, adopting the re-share window's cap — `reducer_tests::re_issued_from_pending_adds_entitlements`, `reducer_tests::re_issued_from_pending_adopts_the_window_max_uses`, `claim_security::reissued_single_use_window_replaces_a_raised_cap`, `api_invites::a_pending_ticket_with_an_elapsed_constraint_window_is_reissued` | becomes `Revoked` with the entitlement cascade — `reducer_tests::revoke_from_pending_produces_cascade_effect`, `api_tickets::revoke_ticket_marks_ticket_revoked`                                        | full set replaces and Cedar regenerates (TLC-001) — `api_tickets::constraint_update_replaces_whole_constraint_set`, `reducer_tests::constraints_updated_full_set_replaces_max_uses` | becomes `Expired` — `reducer_tests::expired_from_pending`, `api_tickets::issued_ticket_with_past_expiry_is_cleaned_up`                                                                 | pending tickets and their entitlements are revoked — `api_share_removal::remove_share_revokes_pending_tickets` | rebuilt verbatim by replay — `projection_cache_tests::ticket_state_cache_matches_projected_ticket_after_rebuild` |
| `Claimed`  | `ConsumerBound` is a no-op (already bound) — `reducer_tests::claimed_consumer_bound_is_noop`; new claimants still gate per entitlement (§ "Entitlement Claim Flow")                                        | becomes `Pending` with fresh entitlements (200 + new entitlement id) — `reducer_tests::re_issued_from_claimed_reactivates`, `api_tickets::share_ticket_returns_conflict_for_claimed_ticket` (the name is stale; the test asserts the re-issue)                                                                                                                                                        | becomes `Revoked` with the cascade — `reducer_tests::claimed_can_be_revoked`, `api_entitlements::ticket_revoke_cascades_to_entitlements`, `api_grants::ticket_revoke_cascades_to_projected_peer_access` | rejected (`InvalidTransition`); the API answers 400 (§ "Ticket Constraint Updates") — UNBOUND                                                                                       | per-entitlement `EntitlementExpired` only; a ticket-level `Expired` on `Claimed` is an `InvalidTransition` — `reducer_tests::entitlement_expired_is_noop_in_every_state`               | claim history remains (§ "Space Removal Cascades to Tickets") — UNBOUND                                        | UNBOUND                                                                                                          |
| `ReIssued` | the fresh entitlements are claimable past the old deadline — `claim_security::reissued_invite_after_deadline_passes_is_claimable`                                                                          | adds further entitlements (the post-event state is `Pending`) — `reducer_tests::re_issued_from_pending_adds_entitlements`                                                                                                                                                                                                                                                                             | as `Pending` — `reducer_tests::revoke_from_pending_produces_cascade_effect`                                                                                                                             | as `Pending` (TLC-001) — UNBOUND                                                                                                                                                    | the re-share window's `expires_at` governs — UNBOUND                                                                                                                                   | as `Pending` — UNBOUND                                                                                         | the window survives the projection rebuild — `claim_security::reissue_window_survives_projection_rebuild`        |
| `Revoked`  | terminal: rejected — `reducer_tests::revoked_state_rejects_all_events`; the join path rejects — `join_pipeline_tests::step1_rejects_revoked_ticket`                                                        | 409 Conflict, revocation is terminal (§ "Ticket Determinism and Conflict Handling") — `api_tickets::share_ticket_returns_conflict_for_revoked_ticket`                                                                                                                                                                                                                                                 | terminal: rejected — `reducer_tests::revoked_state_rejects_all_events`                                                                                                                                  | terminal: rejected — `reducer_tests::revoked_state_rejects_all_events`                                                                                                              | nothing to sweep; `EntitlementExpired` is a no-op — `reducer_tests::entitlement_expired_is_noop_in_every_state`                                                                        | revoked history remains (§ "Space Removal Cascades to Tickets") — UNBOUND                                      | UNBOUND                                                                                                          |
| `Expired`  | rejected at the join gate — `join_pipeline_tests::step1_rejects_expired_ticket`                                                                                                                            | becomes `Pending` with the re-share window (§ "Re-Issue State Transitions") — `reducer_tests::re_issued_from_expired_reactivates`, `api_tickets::share_ticket_reissues_expired_ticket`                                                                                                                                                                                                                | `InvalidTransition` — UNBOUND                                                                                                                                                                           | `InvalidTransition`; the API answers 400 (§ "Ticket Constraint Updates") — UNBOUND                                                                                                  | the processed marker stops a repeat cascade (AUTH-011) — `reducer_tests::entitlement_expired_is_noop_in_every_state`, `api_grants::expiry_terminal_marker_survives_projection_rebuild` | expired history remains (§ "Space Removal Cascades to Tickets") — UNBOUND                                      | the expiry terminal marker survives replay — `api_grants::expiry_terminal_marker_survives_projection_rebuild`    |

## § Cross-Version Enum Compatibility

<!-- Informed by: [User-story-12], [User-story-107] -->

`TicketEvent` and `TicketState` deserialize forward-compatibly (`#[serde(other)]`): an event
written by a newer version decodes as `TicketEvent::Unknown` and the reducer skips it without
error, and a state from a newer version makes the reducer a no-op — an older instance can
replay a newer event log. Bound tests (`packages/backend/src/domain/ticket_reducer.rs`):
`unknown_event_deserializes_from_future_variant`, `unknown_state_deserializes_from_future_variant`,
`reducer_skips_unknown_event_without_error`, `reducer_no_ops_on_unknown_state`.

## § Ticket Revocation

<!-- Informed by: [User-story-12], [User-story-6] -->

`POST /api/tickets/revoke` revokes a ticket:

- A `TicketEvent::Revoked` event sets the projected ticket status to `Revoked`
- Revocation is valid from both `Pending` and `Claimed` states (e.g., share removal revokes all active tickets regardless of claim status), and both drive the same cascade — revoking a fully-claimed ticket is not a no-op. Bound tests: `api_tickets::revoke_ticket_marks_ticket_revoked` (pending), `api_tickets::revoke_claimed_ticket_transitions_to_revoked` (claimed, the claim driven through `/api/invites/redeem`). `Expired` and `Revoked` tickets answer with their current state
- Pending entitlements of the revoked ticket project as `Revoked` with it; an entitlement that was already claimed keeps its `Claimed` status and loses access through its grant. `EntitlementRevoked` stays the single-entitlement owner event (§ "Entitlement Revocation")
- Peer grants created through those entitlements are revoked through `PeerEvent::GrantRevoked`
- The affected shares' read-sync tasks are stopped on this node only, and whitelists drop peers left without grants (`specs/authorization.md` § "Ticket Revocation Cascade")
- Revocation is terminal: `/api/invites/create` for the space answers `409` from any prior state (§ "Ticket Determinism and Conflict Handling"). Bound test: `api_tickets::share_ticket_returns_conflict_for_revoked_ticket`
- Peers who joined via this ticket's entitlements retain access until separately revoked if no grant-revocation event applies to them

## § Ticket Constraint System

<!-- Informed by: spdd/analysis/08-ticket-architecture-design.md, [User-story-12] -->

Tickets support composable constraints:

- `{"type": "max_uses", "max": N}` — caps the claims that bind a new grantee; the already-bound node's re-claim is idempotent and never consumes use-count (CONFORM-003)
- `{"type": "expires_after", "durationSecs": N}` — time-limited access from creation
- **TLC-003.** An unknown constraint `type` is rejected at deserialization (the request fails);
  there is no ignore-unknown fallback. Bound test:
  `domain::ticket_policy::tests::unknown_constraint_type_is_rejected_at_deserialization`. <!-- invariant: TLC-003 -->

Constraints generate Cedar `when` clauses via `TicketPolicyEngine`.

## § Entitlement Creation

<!-- Informed by: [User-story-12] -->

Each ticket can have multiple entitlements (via `entitlementCount`):

- Each entitlement gets a random UUID
- Has its own Cedar policy (scoped to `principal == Entitlement::"{uuid}"`)
- Starts pending with no grantee binding in the ticket projection
- `max_uses` defaults to 1 if not specified via constraints
- Every issuance appends its own entitlements: minting another invite for the same Space adds a link to the existing ticket instead of returning one a previous call handed out (§ "Ticket Issuance")

## § Entitlement Revocation

<!-- Informed by: [User-story-12] -->

`POST /api/entitlements/revoke` revokes a specific entitlement:

- A `TicketEvent::EntitlementRevoked` event sets the projected entitlement status to `Revoked`
- Grants established through that entitlement are revoked with `PeerEvent::GrantRevoked`; the re-share edges this node issued toward that peer for the share are revoked in the same append (`EdgeEvent::EdgeRevoked`, `specs/authorization.md` § "Transitive Re-Share Write Forward", AUTH-043); the peer's whitelist entry is removed (`PeerEvent::WhitelistRevoked`) and its connections closed when no other grant remains, and read sync for the share stops (`SyncEvent::ReadSyncStopped`) when no other grantee holds it. Grants of sibling entitlements are untouched. No trust event accompanies the removal: this path runs on the Space's owner, which holds no trust row for the peer (`specs/authorization.md` § "Peer Revocation", AUTH-041). Bound tests: `api_grants::entitlement_revoke_cascades_to_grant_and_sync`, `api_grants::entitlement_revoke_leaves_sibling_grants_untouched`, `api_grants::entitlement_revoke_emits_its_event_set`
- Returns 404 if the entitlement does not exist in the projection

## § Entitlement Listing

<!-- Informed by: [User-story-12] -->

`GET /api/entitlements?ticketId=X` lists entitlements for a ticket:

- Returns all projected entitlements with their current status, grantee, and use count

## § Ticket Expiry Cleanup

<!-- Informed by: [User-story-12], [User-story-9] -->

Expired tickets are represented by events and projections:

- Expiry enforcement emits expiry/revocation events for tickets and entitlements whose constraints are no longer satisfied
- The enforcement sweep appends `TicketEvent::EntitlementExpired` for each entitlement it cascade-revokes; the projection then marks that entitlement `Expired` with its expiry processed, so the cascade cannot repeat (AUTH-011 in `specs/authorization.md` § "Periodic Authorization Enforcement"). `EntitlementRevoked` remains the owner-driven revocation event
- Projection caches expose the current status used by list and join paths
- Historical events remain in the append-only log for audit and replay

## § Ticket Constraint Updates

<!-- Informed by: [User-story-12], [User-story-105] -->

`POST /api/tickets/constraints` updates constraints on an existing ticket:

- Appends a ticket constraint update event
- **TLC-001.** The request's constraint list replaces the projected ticket constraint set exactly:
  constraints omitted from the request are dropped from the projection and from the response. The
  projected expiry follows the set's `expires_after` (`created_at + durationSecs`; absent → no
  deadline), and the Cedar policies in the projected ticket state — the ticket's own and every
  entitlement's, the latter being the claim gate — are regenerated from the new set.
  ([User-story-105]) <!-- invariant: TLC-001 -->
- **TLC-002.** A `ConstraintsUpdated` event written as a lone `new_max_uses` (the shape used before
  the full-set payload) decodes and replays as a max-uses-only update: only the `max_uses`
  constraint is replaced and the rest of the set is left untouched. ([User-story-105]) <!-- invariant: TLC-002 -->
- Only works on `Pending` tickets; any other status answers `400`

## § Space Removal Cascades to Tickets

<!-- Informed by: [User-story-12], [User-story-3] -->

When a Space is removed:

- All pending projected tickets for the Space are revoked via events
- Pending entitlements for those tickets are cascade-revoked via events
- Claimed/revoked ticket history remains in the event log for audit
