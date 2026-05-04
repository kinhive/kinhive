# REASONS Canvas — Continuous Authorization Enforcement (Phase 2)

| Field       | Value                                                                                        |
| ----------- | -------------------------------------------------------------------------------------------- |
| **Feature** | [User-story-6] Continuous Authorization Enforcement — Phase 2                                |
| **Scope**   | Periodic re-validation: automatic entitlement expiry cascade via background enforcement loop |
| **Owner**   | Agent                                                                                        |
| **Status**  | Implemented                                                                                  |
| **Created** | 2025-07-04                                                                                   |

---

## R — Requirements

Source: `requirements/[User-story-6]continuous-authorization-enforcement.md`

### Phase 2 Acceptance Criteria (this Canvas)

- A background task periodically (every 10s) checks for entitlements past their `expires_at` deadline.
- Expired entitlements cascade to linked peer grants: grants are removed, sync tasks stopped, whitelist cleaned.
- `EntitlementExpired` activity events are recorded for each expired entitlement.
- Integration test: issue ticket with 1s expiry → verify grant is automatically cascade-removed after expiry.

---

## E — Entry Points

| Layer   | File                             | Change                                                                                |
| ------- | -------------------------------- | ------------------------------------------------------------------------------------- |
| Store   | `src/store/entitlement_store.rs` | Added `expire_due_entitlements_returning_ids()` — returns IDs of expired entitlements |
| Store   | `src/store/activity.rs`          | Added `EntitlementExpired` variant to `ActivityEventKind`                             |
| Service | `src/services/peer_service.rs`   | Added `enforce_authorization_once()` + `start_authorization_enforcement_loop()`       |
| App     | `src/lib.rs`                     | Wires enforcement loop into `ServerHandles`; aborts on shutdown                       |
| Tests   | `tests/api.rs`                   | Added `entitlement_expiry_cascades_grants_via_enforcement`                            |
| Spec    | `specs/authorization.md`         | Added § Periodic Authorization Enforcement                                            |

---

## A — Assumptions & Constraints

- **Time-based expiry only**: Phase 2 enforces `expires_at` on entitlements. Full Cedar policy re-evaluation (e.g., dynamic context changes beyond time) is deferred.
- **10-second granularity**: Enforcement runs every 10 seconds. A peer with an expired entitlement may retain access for up to 10 seconds past expiry.
- **Entitlement-grant linkage**: Relies on `granted_via_entitlement_id` FK in `peer_grants` table.
- **Claimed entitlements**: Enforcement also expires entitlements with status `claimed` (not just `pending`), so active sessions are caught.

---

## S — Shape (Architecture)

```mermaid
flowchart TD
    A[Background: 10s interval] --> B[expire_due_entitlements_returning_ids]
    B --> C{Any expired?}
    C -->|No| A
    C -->|Yes| D[list_grants_by_entitlement_ids]
    D --> E[For each grant]
    E --> F[Remove grant]
    E --> G[Stop sync task]
    E --> H{Peer has other grants?}
    H -->|No| I[Remove from whitelist]
    H -->|Yes| E
    E --> J[Record EntitlementExpired activity]
    J --> A
```

---

## O — Outcomes & Observability

- Expired entitlements are automatically enforced without manual revocation.
- `EntitlementExpired` activity events visible in the activity stream.
- Enforcement loop logs cascade details to stdout.

---

## N — Norms

Per `spdd/template/backend-norms.md`:

- Services own business logic; the enforcement loop is in `peer_service`.
- Integration tests use real stores via `with_app_state`.

---

## S — Safeguards

Per `spdd/template/global-safeguards.md`:

- Enforcement is idempotent — re-running produces no side effects if no expired entitlements exist.
- Only `expires_at` is checked (no arbitrary SQL evaluation).
- Shutdown aborts the enforcement task cleanly via `JoinHandle::abort()`.
