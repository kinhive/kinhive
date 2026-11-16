# Analysis: One revocation service owns the event set

## Status

- State: Active
- Readiness: implemented in the same change; this file records the settled forks.
- Source: GH-170.

## Business Input

Every revocation entry point builds its own `Vec<DomainEvent>`. Six paths do it —
`revoke_peer`, `revoke_peer_share`, `ticket_revoke`, `entitlement_revoke`,
`enforce_authorization_once` (the expiry sweep) and `share_remove`. Nothing diffs them against a
shared definition, so a path can omit an event and no gate notices: `revokeShare` shipped without
`SpaceTrustRevoked`, which kept the revoked provider in the fetch's provider set (#498), because
`revoke_peer` had the event and the two were written independently.

The specs then repeated the asymmetry as if it were enforcement: `§ Ticket Revocation Cascade` and
`§ Per-Share Peer Revocation` described "whitelist and trust events" removing the peer from
projected access state on the owner.

## Decisions taken

**D1 — The service maps facts to events, and the caller supplies the facts.** A pure
`events_for_grant_removal(&GrantRemoval, &HeldTrustGrants) -> Vec<DomainEvent>` is the unit-tested
core: no store handle, no async, so the rule can be asserted on both directions in milliseconds. A
thin `revoke_grants(state, &removal, caller_events)` loads the held trust rows, appends the derived
events after the caller's own domain events, emits once with `emit_strict`, then runs the side
effects. One call per path is what makes the omission impossible; a helper each path still had to
remember to call would not be.

**D2 — The trust gate is the row's per-Space entry, not the row's existence.** `TrustEvent::
SpaceTrustRevoked` removes one `space_id` key from `trust:{granter}:{grantee}`. So the event is
emitted exactly where that key is present, which is the condition under which the append changes
anything. A row that exists but names only other Spaces — or only the wildcard — would make the
event inert too, and "emit when the stream exists" would pass a test that the wildcard case
contradicts.

**D3 — The owner-side paths emit no trust event, and that is the rule.** `trust:{provider}:{us}`
is written only by `join_service::record_peer_grants`, i.e. only on a node that joined the Space as
a grantee. The owner never joins its own Space (self-join refused), so on the owner no row exists
for any peer and the four owner-side cascades legitimately emit nothing. `revoke_peer`'s
unconditional emission on the owner was inert by symmetry; it now emits only where a row is held,
which is the behaviour change AC2 records. This is stated as AUTH-041 rather than left implicit,
because a future path would otherwise re-derive it and get it wrong in either direction.

**D4 — `AllGrantsRevoked` stays a full-peer event.** `revoke_peer` announces that the peer's whole
grant set is gone; the per-share and cascade paths do not, and the reducer resets the counter on
the event, so emitting it per-share would misreport `active_grants`. It is a field the caller sets,
not something derived from `grants.len()`.

**D5 — The caller keeps its own domain events, the service owns the revocation ones.** Ticket
revocation must write `TicketEvent::Revoked`, entitlement revocation
`EntitlementRevoked`, the sweep `EntitlementExpired`/`Expired`, Space removal
`WatcherStopped`/`AllStopped`. Those are not grant-removal events and stay at their call sites,
passed in as `caller_events` so the whole cascade is still one atomic `emit_strict` append.

**D6 — Post-emit side effects keep their order and gain one call.** Read-sync stops first, then
whitelist and transport state. `share_remove` previously revoked the whitelist entry without
`disconnect_peer`; the shared path now calls it, which is a no-op in Open mode (AUTH-022) and the
consistent behaviour for a Strict-mode node.

**D7 — AUTH-041, not AUTH-042.** #503 also claims AUTH-041 for the one-sidedness boundary, but it
is still `state:defined` and does not exist in the tree; the highest defined ID there is AUTH-040.
Whoever lands second renumbers.

## What this does not do

- It does not notify the revoked peer: no channel carries a revocation (no `TrustEvent` on the wire
  in `protocol/` or `sync/`). Out of scope, an owner decision, carded separately.
- It does not wire up `content_providers.remove_provider`: the trust filter is the exclusion.
- It does not add an endpoint, a field or a schema: `openapi.json` must not move.
