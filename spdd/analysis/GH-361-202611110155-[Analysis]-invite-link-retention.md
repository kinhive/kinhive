# Analysis: Retention for expired pending invite links

## Status

- State: Active
- Readiness: Canvas-ready — the window, the clock it is measured from and the prune boundary are
  settled below; the Canvas is `spdd/prompt/GH-361-202611110155-[Feat]-invite-link-retention.md`.
- Source: GH-361

## Business Input

Source: GitHub issue GH-361. GH-355 gave an unredeemed invite link its own clock
(`link_expires_at`). Nothing removes those links afterwards: an unclaimed invitation stays in the
event log, in `ticket_state_cache` and in `snapshots` forever, even though the claim gate denies it
and `GET /api/invites/list` derives `expired` from the deadline. The count is bounded by the number
of invites ever created, so there is no unbounded growth today — the question is what the retention
rule should be, decided by policy before an operator has to react to disk or row-count pressure.

## Linked Work Items

- GH-361 — this analysis.
- GH-365 — the link clock (`link_expires_at`), closed and verified; the field this retention window
  is measured from.
- GH-355 — the analysis and Canvas that introduced the link lifetime; § "Invite Link Lifetime" in
  `specs/ticket-lifecycle.md` is the contract this change extends.
- `specs/ticket-lifecycle.md`, `specs/api-surface.md`, `specs/authorization.md` § "Event Compaction".

## Current behavior (verified on `origin/main` @ `e9ee08d`)

| Concept           | Location                                                    | Behavior                                                                                                                                                                                              |
| ----------------- | ----------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Link clock        | `packages/backend/src/domain/ticket_reducer.rs:56-59,70-72` | `Issued.link_expires_at` and `EntitlementCreated.link_expires_at`, both `#[serde(default)] Option<String>`. Absent in events written before the field existed.                                        |
| Projection        | `packages/backend/src/store/projection_cache.rs:582-631`    | The ticket carries the deadline of the invitation issued with it; each entitlement falls back to it (`link_expires_at.or_else(ticket_ref.link_expires_at)`).                                          |
| Derived expiry    | `packages/backend/src/store/projection_cache.rs:765-773`    | A `Pending` entitlement reads as `Expired` when past `expires_at`, or — unbound only — past `link_expires_at`. Nothing is written; the status is recomputed on every projection.                      |
| Storage shape     | `packages/backend/src/sql/migrations/0000_init.sql`         | Tickets and entitlements are event-replay projections. There is **no** ticket or entitlement table: the log lives in `events`, the replay baseline in `snapshots`, the cache in `ticket_state_cache`. |
| Compaction        | `packages/backend/src/store/event_store.rs:288-420`         | Terminal streams lose pre-snapshot events older than `EVENT_STREAM_RETENTION_DAYS`; active streams are snapshot-folded. A `Pending` ticket is non-terminal, so it is never compacted away.            |
| Enforcement sweep | `packages/backend/src/services/peer_service.rs:300-520`     | A lapsed link deadline cascades to nothing; only an elapsed access window expires an entitlement and revokes grants.                                                                                  |
| Join provenance   | `packages/backend/src/handlers/join_pipeline.rs:694-703`    | `joined_tickets.issued_ticket_id` points at the issuer-side ticket of a Space this node joined.                                                                                                       |
| Admin surface     | `packages/backend/src/handlers/admin.rs`                    | `POST /api/admin/compact` is the only admin route; the pattern for a new one is established.                                                                                                          |
| Activity feed     | `packages/backend/src/store/activity.rs:12-30`              | `ActivityEventKind` is a serialized enum rendered generically by the web client (`formatTelemetryLabel`), so a new variant needs no web change.                                                       |

The consequence: a lapsed invitation is denied at claim time and reads as `expired` in listings,
but its event log, snapshot and cache row persist indefinitely. Nothing measures retention from the
link clock, and no sweep exists that could.

## Requirements

- **R1** Bound the history of invitations nobody acted on, measured from the link clock GH-355 added.
- **R2** Never touch a record that carries access or audit value: claimed, revoked and swept rows.
- **R3** The pass must be idempotent and safe to rerun — a second pass over the same store removes
  nothing.
- **R4** Make the sweep observable: how many rows were removed, and when it last ran.
- **R5** (derived) The retention window is policy, not a computed deadline: a link that lapses is
  retained for days afterwards, so the sweep runs on a fixed interval rather than waking on the
  deadline.

## Strategic Approach

### (a) Prune at the ticket level, keyed on the link clock — CHOSEN

A ticket is prunable when it is still `Pending` and **every** entitlement is an untouched
invitation whose own clock lapsed more than the window ago. The pass deletes the ticket's event
log, snapshot and `ticket_state_cache` row in one transaction.

```mermaid
graph TD
    T[Ticket stream] --> Q{status Pending?}
    Q -->|no| KEEP[Keep: claimed/revoked/expired history]
    Q -->|yes| E{Every entitlement untouched?}
    E -->|no| KEEP
    E -->|yes| C{Every clock past window?}
    C -->|no| KEEP
    C -->|yes| J{Referenced by a join record?}
    J -->|yes| KEEP
    J -->|no| DEL[Delete events + snapshot + cache row]
```

Why ticket-level rather than entitlement-level: an entitlement is not a row, it is an event. There
is no table to delete one entitlement from — deleting its `EntitlementCreated` and
`EntitlementClaimed` events would rewrite history and change what the reducer replays. A ticket is
the unit the storage actually has (one stream, one snapshot, one cache row), and a `Pending` ticket
with no live link is exactly the history nothing reads.

Why "every entitlement", not "any": one `Pending` ticket can carry several links with different
deadlines (§ "Invite Link Lifetime"). One live link keeps the whole ticket, or the sweep would
destroy a redeemable invitation.

Why the projected `Expired` status is not disqualifying: for an unbound row it is _derived_ from the
link clock (`projection_cache.rs:765-773`), so it says nothing about whether the record carries
history. The disqualifiers are the recorded ones — a bound grantee, a `Claimed`/`Revoked` status,
or the enforcement sweep's `expiry_cascade_done` marker.

### (b) Prune the individual entitlement events — rejected

Deleting `EntitlementCreated` for one lapsed entitlement inside a ticket that still has a live
sibling. Rejected: it rewrites the event log, so a replay produces a different ticket than the one
that was written, and `entitlement_count`/`max_uses` in the `Issued` event would no longer match the
surviving entitlements. It also buys nothing — the ticket's snapshot and cache row survive anyway,
which is where the storage actually sits.

### (c) Rely on compaction alone — rejected

`compact_terminal_streams` already deletes pre-snapshot events for terminal streams. A `Pending`
ticket is non-terminal (`is_terminal_stream` → `TicketState::is_terminal` is
`Revoked | Expired`), so compaction never touches it, and the snapshot plus cache row would survive
regardless. Making a lapsed link mark the ticket `Expired` would be a behaviour change to the
lifecycle (a lapsed link deliberately never expires the ticket — TLC-004) and would still leave the
snapshot and cache row behind.

### Comparison

| Axis                       | (a) Ticket-level prune     | (b) Entitlement-event delete | (c) Compaction only         |
| -------------------------- | -------------------------- | ---------------------------- | --------------------------- |
| Storage actually reclaimed | events + snapshot + cache  | events only                  | pre-snapshot events only    |
| Replay stays faithful      | yes — whole stream removed | no — rewritten log           | yes                         |
| Needs a lifecycle change   | no                         | no                           | yes (lapsed link ⇒ Expired) |
| Idempotent                 | yes (rows gone ⇒ zero)     | no (log rewritten each pass) | yes                         |
| Risk to live access        | none (untouched-only gate) | medium                       | medium (status change)      |

## Risks & Gaps

- **Deleting a ticket a join record points at** would strip a joined Space's provenance. Mitigated by
  the join-record guard; bound by `invite_retention::prune_skips_a_ticket_a_join_record_references`.
- **A store with no clock anywhere** (every event written before GH-355) is never pruned. That is
  deliberate — there is no window to measure — and bound by
  `services::invite_retention::tests::a_row_without_a_clock_is_never_prunable`.
- **The window is a policy number, not a measurement.** 30 days is a default chosen to be
  comfortably longer than any plausible invite lifetime; it is configurable
  (`INVITE_LINK_RETENTION_DAYS`) precisely because the right value is an operator's call.
- **Concurrent prune and claim.** A claim on a prunable ticket can only succeed if the link clock has
  not passed, and the gate requires the clock to be past the window — so a ticket eligible for
  pruning is already unclaimable. The sweep and the claim gate both run under the store's connection
  mutex, so the delete cannot interleave inside a claim's transaction.
- **Snapshot/cache consistency.** The three deletes share one transaction; a partial delete would
  leave a snapshot whose event log is gone, which is the replay-baseline corruption the compaction
  code guards against.

## Ready-for-Canvas Checklist

- [x] Storage shape verified against `sql/migrations/` — no ticket or entitlement table exists.
- [x] Retention clock named and its fallback resolved (`link_expires_at`, else `expires_at`).
- [x] Prune boundary stated as a predicate, with the two exceptions (live link, join record).
- [x] Observability surface named (log line + activity entry + admin route).
- [x] Idempotence argued from the storage, not asserted.
- [x] Bound tests named for every acceptance criterion.
