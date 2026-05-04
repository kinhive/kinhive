# Analysis: Ticket Re-Sharing Without Revocation

## Status

- State: Analysis complete
- Execution: Not started
- Priority: High (user-reported friction)

## Problem Statement

Current ticket issuance for the same doc+mode+node is blocked when a prior ticket exists in non-`Pending` state:

```
Existing Ticket Status → Outcome
─────────────────────────────────
Pending    → Return existing ticket (idempotent, correct)
Claimed    → 409 Conflict ("already fully claimed")
Revoked    → 409 Conflict ("revoked")
Expired    → 409 Conflict ("expired")
```

This forces the user to revoke-then-recreate every time they want to re-share a Space that was previously shared. For repeated sharing of the same Space (e.g., sharing a folder with multiple people over time), the workflow is:

1. Share folder → get ticket
2. All uses consumed (Claimed) or ticket expires
3. Want to share again → **409 Conflict** → must revoke old ticket first
4. Revoke old ticket → cascades grants, stops sync for existing peers
5. Re-share → new ticket

Steps 3-5 are unnecessary friction and step 4 has destructive side effects for existing peers.

## Root Cause

Iroh generates **deterministic** tickets for the same doc+mode+node. The `find_or_create_issued` logic treats the deterministic ticket string as a unique key and refuses to create a "new" ticket when one already exists with the same string.

## Proposed Solutions

### Option A: Allow New Entitlements on Existing Tickets (Recommended)

Instead of rejecting the request, allow issuing **additional entitlements** against the same ticket:

```
POST /api/shareTicket { docId, mode, entitlementCount: 3 }

If existing ticket is Pending:
  → Add 3 new entitlements to existing ticket (current behavior: return existing)
  
If existing ticket is Claimed/Expired:
  → Reactivate ticket to Pending status
  → Add new entitlements
  → Old (claimed/expired) entitlements remain for audit
  → Return updated ticket
  
If existing ticket is Revoked:
  → 409 Conflict (intentional revocation should be respected)
```

**Rationale**: The ticket string is the same (deterministic), so there's no reason to create a separate database record. The ticket is just a transport mechanism — the real access control is in the entitlements.

```mermaid
stateDiagram-v2
    [*] --> Pending: Issue ticket
    Pending --> Pending: Add entitlements
    Pending --> Claimed: All entitlements consumed
    Claimed --> Pending: Re-issue (add entitlements)
    Pending --> Expired: Time elapsed
    Expired --> Pending: Re-issue (add entitlements)
    Pending --> Revoked: Manual revoke
    Revoked --> [*]: Terminal (re-share requires new doc share)
```

**Pros**:
- Minimal API change (same endpoint, new behavior)
- No cascade disruption for existing peers
- Claimed/expired entitlements preserved for audit
- Revoked state remains terminal (intentional revocation respected)

**Cons**:
- Existing ticket record mutates status back to Pending
- Cedar policies accumulate (need cleanup strategy)

### Option B: Separate Ticket Records with Shared Transport

Allow multiple ticket records for the same doc+mode+node, each with independent entitlements:

```
POST /api/shareTicket { docId, mode, entitlementCount: 3 }
→ Always creates a new ticket record (new UUID)
→ Shares the same iroh DocTicket string (deterministic)
→ Each record has independent entitlements and lifecycle
```

**Pros**: Clean separation, no mutation of existing records.
**Cons**: Multiple active tickets for the same share is confusing. List endpoints return duplicates. Which one does the user revoke?

### Option C: Auto-Revoke-and-Replace

On re-share attempt against Claimed/Expired ticket:
- Automatically revoke the old ticket (but **skip** grant cascade)
- Create a fresh ticket record
- Old entitlements/grants remain valid (no disruption)

**Pros**: Clean record per issuance cycle.
**Cons**: "Revoked" status becomes ambiguous (manual vs auto). Grant cascade skip is a special case that complicates the revocation model.

## Recommendation

**Option A** — allow new entitlements on existing tickets. It's the least disruptive change, respects the deterministic ticket model, and avoids cascade damage to existing peers.

## Impact on Specs

If Option A is adopted:

- `specs/ticket-lifecycle.md` § Ticket Issuance: Update conflict handling table
- `specs/ticket-lifecycle.md` § Ticket Determinism: Document re-activation flow
- `specs/ticket-lifecycle.md` § Ticket Statuses: Document that Claimed/Expired can transition back to Pending
- New § Ticket Re-Issuance section

## Implementation Sketch (Option A)

1. **Store change**: `find_or_create_issued` → on Claimed/Expired match, update status to `Pending` and return the record.
2. **Entitlement creation**: Same as current — append new entitlements with fresh UUIDs.
3. **Cedar policy**: Append new entitlement policies to existing policy set (no removal of old forbid policies — they target expired entitlement IDs that won't match new ones).
4. **Activity event**: Record `TicketReissued` event with old status and new entitlement count.
5. **API response**: Return the updated ticket record (same `id`, refreshed status).

## Acceptance Criteria (for future story)

- [ ] Re-sharing a Claimed ticket adds new entitlements and reactivates to Pending.
- [ ] Re-sharing an Expired ticket adds new entitlements and reactivates to Pending.
- [ ] Re-sharing a Revoked ticket still returns 409 Conflict.
- [ ] Existing peers' grants and sync tasks are not disrupted by re-issuance.
- [ ] Old entitlements remain in the database for audit (status unchanged).
- [ ] Ticket list endpoint shows one ticket per doc+mode (not duplicates).

## Related Artifacts

- `specs/ticket-lifecycle.md` § Ticket Determinism and Conflict Handling
- `packages/backend/src/store/entitlement_store.rs` — `find_or_create_issued`
- `packages/backend/src/handlers/tickets.rs` — `issue_ticket`
- `docs/08-ticket-architecture.md`
