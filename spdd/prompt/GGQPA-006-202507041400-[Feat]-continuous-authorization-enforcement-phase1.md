# REASONS Canvas — Continuous Authorization Enforcement (Phase 1)

| Field       | Value                                                                                          |
| ----------- | ---------------------------------------------------------------------------------------------- |
| **Feature** | [User-story-6] Continuous Authorization Enforcement — Phase 1                                  |
| **Scope**   | Immediate revocation enforcement: sync-task stopping on peer/share revocation + ticket cascade |
| **Owner**   | Agent                                                                                          |
| **Status**  | Implemented                                                                                    |
| **Created** | 2025-07-04                                                                                     |

---

## R — Requirements

Source: `requirements/[User-story-6]continuous-authorization-enforcement.md`

### Phase 1 Acceptance Criteria (this Canvas)

- Revoking a peer (`/api/peers/revoke`) stops all active read-sync tasks for shares previously granted to that peer.
- Revoking a peer's share access (`/api/peers/revokeShare`) stops the read-sync task for the specific share.
- Revoking a ticket (`/api/tickets/revoke`) cascades: finds all peer grants created via the ticket's entitlements, removes grants, stops sync tasks, and removes peers from the whitelist if no grants remain.
- Existing tests continue to pass; new integration tests verify cascade and sync-stop behavior.

---

## E — Entry Points

| Layer   | File                            | Change                                                                                 |
| ------- | ------------------------------- | -------------------------------------------------------------------------------------- |
| Sync    | `src/sync/progress.rs`          | Added `stop_doc(&NamespaceId) -> bool` to `ReadSyncManager`                            |
| Store   | `src/store/peer_grant_store.rs` | Added `list_grants_by_entitlement_ids(&[String])`                                      |
| Service | `src/services/peer_service.rs`  | Enhanced `revoke_peer()` and `revoke_peer_share()` with sync-task stopping             |
| Handler | `src/handlers/tickets.rs`       | Enhanced `ticket_revoke` with grant cascade logic                                      |
| Tests   | `tests/api.rs`                  | Added `revoke_peer_share_stops_sync_task` and `ticket_revoke_cascades_to_peer_grants`  |
| Spec    | `specs/authorization.md`        | Updated §Peer Revocation, §Per-Share Peer Revocation; added §Ticket Revocation Cascade |

---

## A — Assumptions & Constraints

- **No per-peer QUIC close**: Iroh 0.98.x has no API to close a single peer's connection. `Endpoint.close()` closes the entire node. Best available mechanism is sync-task abortion + whitelist removal.
- **Doc-level sync granularity**: `ReadSyncManager` tracks sync tasks by `NamespaceId` (document/share), not by peer. Stopping a sync task stops all sync activity for that share, not just for one peer.
- **Entitlement-grant linkage**: Peer grants store `granted_via_entitlement_id`, enabling reverse lookup from entitlement to affected grants.

---

## S — Shape (Architecture)

```mermaid
flowchart TD
    A[POST /api/peers/revoke] --> B[PeerService::revoke_peer]
    B --> C[Collect affected shares]
    B --> D[Remove all grants]
    B --> E[Stop sync tasks per share]
    B --> F[Remove from whitelist]

    G[POST /api/peers/revokeShare] --> H[PeerService::revoke_peer_share]
    H --> I[Remove share grant]
    H --> J[Stop sync task for share]
    H --> K{Other grants remain?}
    K -->|No| L[Remove from whitelist]

    M[POST /api/tickets/revoke] --> N[ticket_revoke handler]
    N --> O[Revoke entitlements]
    N --> P[Find grants by entitlement IDs]
    P --> Q[For each grant: remove + stop sync]
    Q --> R{Peer has other grants?}
    R -->|No| S[Remove from whitelist]
```

---

## O — Outcomes & Observability

- Sync tasks are stopped immediately on revocation (no stale sync after access removed).
- Integration tests verify grant removal and cascade behavior.
- Spec sections updated for traceability.

---

## N — Norms

Per `spdd/template/backend-norms.md`:

- Services own business logic; handlers are thin HTTP adapters.
- Integration tests use `TempDir` and real stores.
- Clippy warnings treated as errors.

---

## S — Safeguards

Per `spdd/template/global-safeguards.md`:

- SQL IN clause uses parameterized queries (no injection).
- Grant removal is idempotent.
- Whitelist removal only when no grants remain (defense-in-depth preserved).
