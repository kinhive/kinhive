# REASONS Canvas: Retention for expired pending invite links

## Linked Work Items

- Story: GH-361 — expired pending invite links are kept forever.
- Analysis: `spdd/analysis/GH-361-202611110155-[Analysis]-invite-link-retention.md` (§ Strategic
  Approach (a) is binding for this Canvas).
- Depends on: GH-365 — the `link_expires_at` clock, closed and verified.
- Specs touched by the implementation: `specs/ticket-lifecycle.md` (§ "Expired Pending Link
  Retention", TLC-005), `specs/api-surface.md` (§ "Route Coverage").

## R — Requirements

### Goal

Bound the history of invitations nobody acted on, measured from the link clock, without touching a
record that carries access or audit value.

### In Scope

1. A retention window (`INVITE_LINK_RETENTION_DAYS`, default 30 days) measured from the
   entitlement's own deadline: `link_expires_at`, else `expires_at`.
2. A prune pass that deletes a prunable ticket's event log, snapshot and `ticket_state_cache` row in
   one transaction.
3. A background sweep (`INVITE_RETENTION_SWEEP_INTERVAL_SECS`, default 3600) plus
   `POST /api/admin/prune-invites` for an on-demand pass.
4. Observability: a `tracing::info!` line with the counts, and an `invite_links_pruned` activity
   entry carrying both counts and its own timestamp.

### Out of Scope

- Revoking access. The existing expiry sweep already does that; a lapsed link revokes nothing.
- Deleting claimed or revoked history, or any record the enforcement sweep marked terminal.
- Per-link analytics, a first-class share-link entity, a new ticket event.
- Any change to access-expiry semantics (`expires_at`, `ExpiresAfter`, Cedar, the sweep).
- Data migration: there is no ticket or entitlement table to alter.

### Acceptance Criteria

- [x] AC1 The retention window is written down in `specs/ticket-lifecycle.md` with a bound test
      naming the prune path; `TLC-005` carries the statement ID.
- [x] AC2 A prune pass removes only pending, window-passed tickets and is idempotent.
- [x] AC3 A test proves claimed and revoked records survive the prune.
- [x] AC4 The pass logs/emits the number of pruned rows.

## E — Entities

```mermaid
classDiagram
    class StoredIssuedTicket {
        id
        share_id
        status
        link_expires_at
        expires_at
    }
    class StoredEntitlement {
        entitlement_id
        issued_ticket_id
        grantee_node_id
        status
        link_expires_at
        expires_at
        expiry_cascade_done
    }
    class InvitePruneStats {
        tickets_pruned
        events_deleted
    }
    StoredIssuedTicket "1" --> "n" StoredEntitlement : projects
    InvitePruneStats ..> StoredIssuedTicket : counts removals
```

`StoredIssuedTicket` and `StoredEntitlement` are projections, not rows: they are rebuilt from the
event log on every read. `InvitePruneStats` is the pass's return value and the admin route's
response body.

## A — Approach

`is_prunable(status, entitlements, retention_days, now)` is the whole decision:

1. The ticket must be `Pending` — a `Claimed`, `Revoked` or `Expired` ticket is history.
2. It must carry at least one entitlement — a ticket with none has no clock to measure.
3. Every entitlement must be untouched: no grantee, no `Claimed`/`Revoked` status, no
   `expiry_cascade_done` marker.
4. Every entitlement's retention clock must be at or before `now - retention_days`.

`prune_expired_pending_links` then drops the tickets a local join record still points at, and hands
the rest to `delete_ticket_streams`, which removes the three row sets in one transaction.

## S — Structure

```mermaid
graph LR
    LOOP[invite_retention loop] --> PRUNE[prune_expired_pending_links]
    ROUTE[POST /api/admin/prune-invites] --> PRUNE
    PRUNE --> PRED[is_prunable]
    PRED --> STORE[SqliteTicketStore]
    PRUNE --> DEL[delete_ticket_streams]
    DEL --> EV[(events)]
    DEL --> SN[(snapshots)]
    DEL --> TC[(ticket_state_cache)]
    PRUNE --> ACT[record_activity]
```

The loop and the route share one function, so the on-demand pass and the scheduled pass cannot
diverge. `delete_ticket_streams` lives on the store beside the compaction deletes, because it is the
same kind of operation on the same three tables.

## O — Operations

```mermaid
sequenceDiagram
    participant L as retention loop
    participant S as SqliteTicketStore
    participant DB as SQLite
    participant A as activity feed
    L->>S: list_projected_issued_tickets()
    S-->>L: tickets
    loop per ticket
        L->>S: projected_entitlements_for_ticket(id)
        S-->>L: entitlements
        L->>L: is_prunable(status, entitlements, window, now)
    end
    L->>S: list_joined()
    S-->>L: join records
    L->>L: drop tickets a join record references
    L->>S: delete_ticket_streams(ids)
    S->>DB: BEGIN
    S->>DB: DELETE events / snapshots / ticket_state_cache
    S->>DB: COMMIT
    S-->>L: InvitePruneStats
    L->>A: record InviteLinksPruned(tickets, events)
```

## N — Norms

- The retention clock is the entitlement's own deadline, never the ticket's `created_at`: a ticket
  can carry links minted at different times.
- A record with no clock is never pruned. Absence of a deadline is not "infinitely old".
- The projected `Expired` status is not consulted for eligibility; the recorded markers
  (`grantee_node_id`, `Claimed`/`Revoked`, `expiry_cascade_done`) are.
- The three deletes share one transaction, so a snapshot never outlives its event log.
- The window and the interval are configuration, not constants in the code.

## S — Safeguards

- **Live access is unreachable.** A ticket is eligible only when every entitlement is unbound and
  unclaimed, so no grant can hang off a pruned row.
- **A live link protects its ticket.** One entitlement inside the window keeps the whole ticket.
- **Join provenance survives.** A ticket a `joined_tickets` row references is never pruned.
- **Rerun is safe.** Deleted rows are gone, so a second pass returns zero for the same store; the
  bound test runs the pass twice and compares the surviving rows.
- **Legacy stores are untouched.** Every event written before GH-355 carries no clock, so the
  predicate is false and the sweep is a no-op on them.
- **The sweep cannot wedge startup.** The loop skips the interval's immediate first tick, and a
  failed pass logs and continues rather than aborting the task.
