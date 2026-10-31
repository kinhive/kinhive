# User Story 13: Ticket Re-Sharing with Entitlement Isolation

## Status

- State: Done
- Readiness: Implemented and verified live on the two-host deployment. 2026-10-28 (build before Story 87): re-share of a fully-claimed ticket PASS (same ticket string, fresh entitlement id, existing peer's grant and sync untouched), entitlement isolation PASS (revoke one -> the untouched sibling keeps syncing), peer-metadata isolation PASS (0 hits for the other peer's node id or addresses in either direction, invite payload carries the owner only), uninterrupted sync PASS (<=12 s file latency across the re-issue), event log PASS (TicketReIssued + EntitlementCreated with the new entitlement id, activity line recorded), revoked-ticket terminality PASS from a Pending ticket. 2026-10-31, AC2 on a build carrying Story 87's window reset (both hosts running the same post-#107 backend binary; no deploy during the gate): a ticket issued with a 15 s redemption deadline read `expired` — ticket and entitlement — once the deadline passed; redeeming its original invite from the joiner answered 403 `ticket unavailable` (preserved behavior); re-sharing the expired ticket answered 200 with a NEW entitlement id and the ticket projection returned to `pending` with a fresh `expiresAt`; the owner's event log carried `TicketReIssued` with the window `{created_at: <re-share time>, expires_at: <fresh deadline>, constraints: [expires_after 3600 s]}` plus `EntitlementCreated` for the new entitlement; redeeming the re-share invite on the joiner answered 200, the joiner recorded the joined space, the owner listed one granted peer, and a file written on the owner reached the joiner in 2.1 s (limit 30 s); the pre-re-share entitlement stayed `expired` after the new claim. Frontend AC superseded by the invite model (Story 32); the dedicated invite management UI stays deferred low-priority polish. Revocation gaps found alongside are Stories 88 and 89; deployment findings are Story 90.
- Priority: Low (remaining items are minor polish, not blocking)
- SPDD Canvas: `spdd/prompt/GGQPA-013-202605101200-[Canvas]-ticket-re-sharing-phase1.md`
- References:
  - `spdd/analysis/GGQPA-XXX-202605041000-[Analysis]-ticket-re-sharing-without-revocation.md`
  - `spdd/analysis/GGQPA-XXX-202605091500-[Analysis]-bilateral-trust-and-sharing-primitives.md`
- Note: The long-term strategic solution (Space Invites via Story 32) is now live. The ReIssued mechanism remains critical infrastructure — it's what makes repeated `create_invite` calls work transparently when a space's existing ticket is fully claimed.

## Strategic Context

This story was a **tactical fix** for the immediate re-sharing problem. The long-term direction (Story 32, now complete) evolved from ticket-centric sharing to the invite model where:

- Each peer independently decides whether to share content they hold (no "original owner" concept visible to recipients)
- Peer discovery uses bilateral, per-space trust (Story 18, not global trust flags)
- Iroh DocTickets are now an internal transport detail, hidden behind Space Invites (`shinv1_...`)

This story's additive-entitlement approach is compatible with that evolution: entitlements remain the access control primitive in both models.

## Problem

When a ticket's entitlements are all claimed or the ticket has expired, the owner cannot issue new invitations for the same share without revoking the existing ticket — which cascades into revoking all active peers' access. This forces a destructive workflow for a routine operation (inviting one more person).

### Current behavior

1. Owner issues ticket T1 with 1 entitlement → entitlement claimed by Peer A.
2. Owner wants to invite Peer B → calls `POST /api/shareTicket` again.
3. Iroh generates the same deterministic ticket string (same doc + mode + node).
4. App finds existing ticket T1 with status `Claimed` → returns **409 Conflict**.
5. Owner must revoke T1 (killing Peer A's access) to issue T2.

## Security Requirements

1. **No metadata spill**: A new peer receiving a re-shared ticket MUST NOT learn anything about existing peers (node_ids, grant history, claim timestamps) **unless both parties have explicitly opted in to mutual discovery** for that specific space (see bilateral trust model in analysis GGQPA-XXX-202605091500). Default: zero peer knowledge. Future multi-source sync (Story 14) will introduce opt-in peer discovery, but it must never be automatic.
2. **No cross-node reuse**: A new entitlement MUST be claimable only by the intended recipient's node, not by new machines of already-entitled peers or by anyone who intercepts the link.
3. **Entitlement isolation**: Each entitlement operates independently — revoking one does not affect others on the same ticket.
4. **Existing peers unaffected**: Adding new entitlements MUST NOT change the access state of already-claimed entitlements.
5. **Source independence**: Each sharing peer presents themselves as the source — recipients should not need to know or care who the "original creator" is. The peer who invited you is your source for that space.

## Security Analysis

### What a ticket string reveals

| Data                           | Included           | Mitigation                                                  |
| ------------------------------ | ------------------ | ----------------------------------------------------------- |
| Owner's node_id                | Yes (in NodeAddr)  | Inherent to P2P — necessary for connection                  |
| Owner's relay URL              | Yes                | Inherent; relay sees both parties regardless                |
| Owner's direct IPs             | Yes (if available) | Standard P2P behavior                                       |
| NamespaceId (document ID)      | Yes                | Needed to join the document                                 |
| Other peers' node_ids          | **No**             | iroh-docs 0.98 does not broadcast peer lists                |
| Entitlement IDs of other peers | **No**             | Only the owner's event store has this; not in ticket string |
| Number of existing peers       | **No**             | Not exposed in ticket or ALPN response                      |

**Key finding**: iroh-docs 0.98 does **not** expose peer membership through sync. Peer B cannot discover Peer A by syncing the same document. The owner learns claimers' node_ids only through TLS handshake during ALPN claim. This provides strong natural isolation between peers.

### Entitlement binding prevents cross-node reuse

When Peer A claims entitlement E1, the `EntitlementClaimed` event immutably binds `E1 → Peer A's node_id`. If Peer A obtains a new machine (new node_id), their old entitlement does not transfer. If Peer A intercepts the link meant for Peer B (containing E2), Peer A's node_id differs from the unbound E2, but E2 is initially unbound — **first-claimer-wins**. This is the existing model and is acceptable: the owner controls distribution of the link+entitlement_id.

### Why "Option B" (new ticket string per invite) is not viable

Iroh generates deterministic tickets per (doc, mode, owner_node). The only way to get a different ticket string is to change one of those inputs — which means creating a new document or using a different node. Neither is acceptable for re-sharing an existing space.

## Proposed Solution: Additive Entitlements on Existing Tickets

When the owner re-shares a claimed/expired ticket, create new entitlements on the same ticket without disturbing existing bindings.

### State transitions

```mermaid
stateDiagram-v2
    [*] --> Pending : Issued (N entitlements)
    Pending --> Claimed : All entitlements claimed
    Pending --> Expired : Time/constraints exceeded
    Claimed --> Pending : ReIssued (new entitlements added)
    Expired --> Pending : ReIssued (new entitlements added)
    Pending --> Revoked : Owner revokes
    Claimed --> Revoked : Owner revokes
    Revoked --> [*] : Terminal (no re-issue)
```

### New event

```rust
TicketEvent::ReIssued {
    additional_entitlements: Vec<String>,  // new entitlement IDs
    max_uses_per_entitlement: u64,
    cedar_policy: Option<String>,
    constraints: TicketConstraints,
}
```

### API change

`POST /api/shareTicket` — when an existing ticket is found with status `Claimed` or `Expired`:

- Instead of 409, create new entitlements and emit `ReIssued` event.
- Ticket status transitions back to `Pending` (has unclaimed entitlements).
- Existing claimed entitlements remain bound and active.
- Return the same ticket string + only the **new** entitlement IDs.

### What the recipient receives

The owner shares: `<ticket_string>#<new_entitlement_id>`

The new entitlement ID is a fresh UUID unknown to any existing peer. The ticket string is the same (deterministic), but the entitlement gate ensures only the holder of the specific entitlement ID can claim access.

### Privacy guarantees

1. **New peer → existing peers**: New peer never learns existing peers' node_ids (iroh-docs isolation). New peer receives only their own entitlement_id.
2. **Existing peers → new peer**: Existing peers see no state change. No events propagate to them. The owner's `/api/sharePeers` endpoint lists peers, but each peer only queries their own owner.
3. **Owner sees all**: Owner's event store tracks all entitlements and bindings. This is intentional — the owner controls access.

## Phases

### Phase 1: Backend — Additive entitlements

- Add `ReIssued` variant to `TicketEvent`
- Update `TicketReducer` to handle `ReIssued`: transition `Claimed`/`Expired` → `Pending`, increment entitlement count
- Modify `share_service::issue_ticket()`: on 409 for `Claimed`/`Expired`, create new entitlements + emit `ReIssued`
- Keep `Revoked` as terminal (no re-issue after explicit revocation)
- Update Cedar policy generation for new entitlements (inherit ticket-level constraints or accept new ones)

### Phase 2: ALPN protocol — Claim new entitlements

- No protocol changes needed — `EntitlementClaimHandler` already validates per-entitlement, not per-ticket
- Verify: new entitlements on a `Pending`-again ticket are claimable through existing ALPN flow
- Add integration test: re-issue → remote claim → binding → sync

### Phase 3: Frontend — Re-share UX

- When "Create link" detects existing claimed ticket, show "Add another invite" option
- Display entitlement list with individual status (claimed/pending/revoked)
- Allow per-entitlement revocation from the ticket details view

### Phase 4: Spec + test hardening

- Update `specs/ticket-lifecycle.md` with re-issue state diagram
- Add E2E test: create → claim → re-issue → new-peer-claim → verify both peers sync
- Add negative test: revoked ticket cannot be re-issued

## Acceptance Criteria

- [x] Owner can re-share a fully-claimed ticket without revoking existing access
- [x] Owner can re-share an expired ticket to extend invitations — verified live 2026-10-31 on the two-host deployment: the expired ticket's original invite stayed unclaimable (403 `ticket unavailable`), the re-share invite claimed on the joiner (200), the ticket window reset to a fresh `expiresAt`, and a file added on the owner synced in 2.1 s (fix in Story 87).
- [x] Revoked tickets remain terminal (cannot re-issue) — verified 409 from a Pending ticket; reaching `Revoked` from a fully-claimed ticket is a separate gap (Story 89).
- [x] New entitlements are independent: revoking one does not affect others
- [x] New peer cannot discover existing peers' node_ids through sync or API (verified: iroh-docs isolation + invite model hides peer info)
- [x] Existing peers' sync is uninterrupted during re-issue (verified: additive-only, no state change for existing grants)
- [x] `ReIssued` event recorded in event log with new entitlement IDs
- [~] Frontend shows per-entitlement status and allows individual revocation — superseded by `GET /api/invites/list` endpoint (Story 32). Per-entitlement revocation available via existing ticket revocation API. Dedicated invite management UI deferred as low-priority polish.

## Scope Out

- Per-entitlement constraints (all entitlements on a ticket share the same constraint set)
- Delegated re-sharing (peer A re-shares to peer C on behalf of owner) — future story
- Relay anonymization (out of scope; relay metadata exposure is a separate concern)

## Risk Assessment

| Risk                                                       | Severity | Mitigation                                                                    |
| ---------------------------------------------------------- | -------- | ----------------------------------------------------------------------------- |
| First-claimer-wins allows interceptor to claim entitlement | Medium   | Owner controls link distribution; entitlement IDs are UUIDs (128-bit entropy) |
| Ticket string in hands of unauthorized party               | Low      | Ticket alone is insufficient — needs valid entitlement ID to claim            |
| Re-issue of expired ticket after long time                 | Low      | New entitlements get fresh constraints; old expired ones remain expired       |
