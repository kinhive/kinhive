# Analysis: Ticket Revocation Sync-Stop Impact on Non-Revoked Peers

## Status

- State: Analysis complete
- Finding: Confirmed issue — sync stops affect all peers sharing the document, not just the revoked peer

## Problem Statement

When a ticket is revoked via `POST /api/tickets/revoke`, the cascade logic in `ticket_revoke` handler:

1. Revokes all entitlements for the ticket
2. Finds all peer grants created via those entitlements
3. For each affected grant: removes the grant **and stops the read-sync task for the share**

The critical issue is in step 3: `state.read_sync.stop_doc(&doc_id).await` stops the **entire** read-sync task for the document (`NamespaceId`), not just the sync for the revoked peer.

## Architecture Root Cause

`ReadSyncManager` tracks tasks by `NamespaceId`, not by peer:

```rust
pub struct ReadSyncManager {
    tasks: Arc<Mutex<HashMap<NamespaceId, JoinHandle<()>>>>,
    //                      ^^^^^^^^^^^ one task per document
}
```

There is **one sync task per document**, regardless of how many peers are connected. When `stop_doc(&doc_id)` is called, it aborts the sync task for that document entirely. This means:

- Peer A and Peer B both have grants for Share X
- Ticket T (used by Peer A) is revoked
- Cascade calls `stop_doc(Share_X_namespace_id)`
- **Both Peer A and Peer B lose their sync task for Share X**

## Is This the Iroh 0.98 Limitation?

**Partially.** The REASONS Canvas for Phase 1 documents:

> **No per-peer QUIC close**: Iroh 0.98.x has no API to close a single peer's connection. `Endpoint.close()` closes the entire node.
> 
> **Doc-level sync granularity**: `ReadSyncManager` tracks sync tasks by `NamespaceId` (document/share), not by peer. Stopping a sync task stops all sync activity for that share, not just for one peer.

The first point (no per-peer QUIC close) is an Iroh limitation. The second point (doc-level sync granularity) is **our architecture choice**, not an Iroh limitation. Iroh-docs sync is document-level — when you subscribe to a document, you sync with all peers who have that document. There's no concept of "sync with peer A but not peer B" at the iroh-docs level.

## Impact Assessment

### Scenario: Owner node with multiple peers

The **owner node** is the one running the revocation. The sync task being stopped is **on the owner node**, not on the peer nodes. Let's trace what actually happens:

1. Owner calls `POST /api/tickets/revoke` for ticket T
2. Owner's cascade: removes Peer A's grant, calls `stop_doc(share_x_id)` on **owner's** ReadSyncManager
3. Owner's read-sync task for Share X is aborted

**But wait**: The owner has **Write** capability. Does the owner even have a read-sync task?

Looking at the startup code in `lib.rs`:
- Watchers are started for Write-capable docs
- Read-sync is started for docs with persisted mirror configs (typically Read-capable docs on joiner nodes)

**Key insight**: On the **owner node** (the one revoking tickets), there typically **isn't** a read-sync task for its own Write-capable shares. The `stop_doc()` call returns `false` (no task found) and is a no-op.

### Scenario: Peer node revoking (if applicable)

If a peer node somehow revokes a ticket (which would require API access on the peer's node), the same logic applies — it stops its own sync task, not the remote peers'.

### Scenario: Periodic enforcement loop

The `enforce_authorization_once` function also calls `stop_doc()` when expiring entitlements. Same analysis applies — it runs on **this node** and stops **this node's** sync tasks.

## Conclusion

```mermaid
flowchart TD
    A[Ticket Revoked on Owner Node] --> B{Does owner have read-sync task for this share?}
    B -->|Write-capable: typically NO| C[stop_doc returns false — no impact]
    B -->|Read-capable: YES| D[Owner's own sync stops — correct behavior]
    
    E[What about remote peers?] --> F[Remote peers are unaware of revocation]
    F --> G[AuthHook whitelist removal blocks future connections]
    F --> H[Existing connections continue until next reconnect attempt]
```

**The sync-stop on ticket revocation is mostly harmless in practice** because:

1. The owner node (running the revocation) typically doesn't have read-sync tasks for its own Write-capable shares.
2. `stop_doc()` only affects **this node's** sync manager — remote peers are unaffected.
3. The real enforcement for remote peers is the **AuthHook whitelist removal**, which blocks future connection attempts.

**However**, there is a real gap: **existing connections are not immediately terminated**. After whitelist removal, the peer can continue syncing until the connection drops and they attempt to reconnect. This is the actual Iroh 0.98 limitation (no per-peer connection close).

## Remaining Risk

If the owner node is also a **joiner** of the same Space (e.g., it joined its own share for testing, or a complex multi-node topology), the `stop_doc()` call would incorrectly stop the owner's own sync. This is an edge case but should be documented.

## Recommendations

1. **Short term (no code change)**: Document in `specs/authorization.md` that `stop_doc` is a local-only operation and does not affect remote peers' sync tasks.
2. **Medium term**: When iroh adds per-peer connection control, switch from `stop_doc()` to per-peer disconnect. Track this as a future enhancement.
3. **Long term**: Consider a `ReadSyncManager` that tracks sync interest per peer, allowing granular sync control independent of iroh's document-level model.

## Spec Updates

The following spec sections should be clarified:

- `specs/authorization.md` § Ticket Revocation Cascade: Add note that `stop_doc` is node-local
- `specs/authorization.md` § Periodic Authorization Enforcement: Same clarification

## Related Artifacts

- `packages/backend/src/handlers/tickets.rs` — `ticket_revoke` cascade
- `packages/backend/src/sync/progress.rs` — `ReadSyncManager::stop_doc`
- `spdd/prompt/GGQPA-006-202507041400-[Feat]-continuous-authorization-enforcement-phase1.md`
- `specs/authorization.md` § Ticket Revocation Cascade
