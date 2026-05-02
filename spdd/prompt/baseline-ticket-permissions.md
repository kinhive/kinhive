# Ticket & Permissions Subsystem — Baseline REASONS Canvas

## Requirements

Provide a robust, constraint-based access control system for P2P document sharing:

- Issue tickets that grant read or write capability to specific shared folders
- Enforce ticket constraints (single-use, multi-use, time-limited) via Cedar policy engine
- Support both local and foreign (cross-peer) entitlement claiming with atomic guarantees
- Enable peer-level grant management with capability hierarchy (Read < Write)
- Allow explicit revocation of tickets, entitlements, and peer grants at any granularity

Scope boundaries:

- Ticket lifecycle management (issue → join → claim → revoke/expire)
- Cedar-based authorization for both tickets and entitlements
- Peer trust bootstrapping (whitelist + persistent trust store)
- Defence-in-depth: transport auth (auth.rs) + application grants (peer_grant_store) + policy constraints (Cedar)
- Out of scope: sync mechanics (handled by sync/ module), filesystem operations (handled by fs/ module)

## Entities

```mermaid
classDiagram
direction TB

class StoredIssuedTicket {
    +id: String
    +share_id: String
    +mode: String
    +ticket: String
    +status: TicketStatus
    +created_at: String
    +expires_at: Option~String~
    +use_count: u64
    +constraints: TicketConstraints
    +cedar_policy: Option~String~
}

class StoredJoinedTicket {
    +id: String
    +share_id: String
    +ticket: String
    +joined_at: String
    +root_path: Option~String~
    +issued_ticket_id: Option~String~
}

class StoredEntitlement {
    +entitlement_id: String
    +issued_ticket_id: String
    +grantee_node_id: Option~String~
    +status: TicketStatus
    +max_uses: u64
    +use_count: u64
    +expires_at: Option~String~
    +created_at: String
    +cedar_policy: Option~String~
}

class StoredPeerGrant {
    +node_id: String
    +share_id: String
    +capability: GrantCapability
    +granted_via_entitlement_id: Option~String~
    +granted_at: String
    +updated_at: String
}

class TicketStatus {
    <<enumeration>>
    Pending
    Claimed
    Expired
    Revoked
}

class TicketConstraint {
    <<enumeration>>
    MaxUses(u64)
    ExpiresAfter(u64)
}

class GrantCapability {
    <<enumeration>>
    Read
    Write
}

class TicketPolicyEngine {
    +schema: Schema
    +authorizer: Authorizer
    +generate_permit_policy() String
    +generate_forbid_policy() String
    +evaluate_join() PolicyDecision
    +evaluate_entitlement_join() PolicyDecision
}

class JoinContext {
    +current_timestamp: i64
    +use_count: u64
}

class PolicyDecision {
    +allowed: bool
    +reason: String
}

class AuthHook {
    +whitelist: Arc~RwLock~HashSet~~
    +mode: AuthMode
    +allow(EndpointId)
    +revoke(EndpointId) bool
    +is_allowed(EndpointId) bool
}

class TrustedPeersStore {
    +path: PathBuf
    +peers: Mutex~HashSet~String~~
    +load(PathBuf) Result~Self~
    +remember_many(ids) Result~usize~
    +remove(EndpointId) Result~bool~
}

class EntitlementClaimRequest {
    +ticket: String
    +entitlement_id: String
}

class EntitlementClaimResponse {
    +ok: bool
    +share_id: Option~String~
    +capability: Option~String~
    +error: Option~String~
}

StoredIssuedTicket "1" -- "*" StoredEntitlement : issues
StoredIssuedTicket "1" -- "*" StoredJoinedTicket : consumed via
StoredEntitlement "1" -- "0..1" StoredPeerGrant : grants access
TicketPolicyEngine --> StoredIssuedTicket : generates policy for
TicketPolicyEngine --> StoredEntitlement : generates policy for
AuthHook --> TrustedPeersStore : loads peers from
```

## Approach

1. **Constraint-Based Authorization**:
   - Cedar policy engine evaluates all join requests against generated permit/forbid policies
   - Forward-compatible constraint system: unknown TicketConstraint variants silently ignored
   - Revocation appends forbid policy (forbid takes precedence over permits in Cedar)

2. **Atomic Entitlement Claiming**:
   - First-claim-wins semantics: `claim_entitlement()` atomically binds grantee_node_id
   - Idempotent for same node (re-claim by same peer returns OK)
   - Rejects different node if already claimed
   - Status auto-transitions Pending → Claimed when use_count ≥ max_uses

3. **Three-Layer Authorization**:
   - Transport layer (auth.rs): Peer whitelist + AuthMode (Strict/Open)
   - Application layer (peer_grant_store): Per-(node, share) grants with capability hierarchy
   - Policy layer (Cedar): Constraint evaluation (time, use_count) on each join attempt

4. **Error handling with AppError enum and thiserror**:
   - Domain errors mapped to HTTP status codes (400/403/404/408/409/500)
   - Cedar policy denials → 403 Forbidden with reason
   - Database errors → 500 Internal

## Structure

### Trait/Interface Relationships

1. `TicketPolicyEngine` uses Cedar `Schema` + `Authorizer` for policy evaluation
2. `AuthHook` implements iroh's `EndpointHooks` trait for transport-level peer filtering
3. All store structs derive `Debug, Clone, Serialize, Deserialize`
4. `AppError` implements `thiserror::Error` + axum `IntoResponse`

### Dependencies

1. Handlers (`handlers/shares.rs`, `handlers/tickets.rs`, `handlers/entitlements.rs`) → Services/Stores
2. `join_pipeline` → `ticket_store`, `ticket_policy`, `entitlement_claim`, `auth`, `trusted_peers`, `peer_grant_store`
3. `entitlement_claim` (network handler) → `ticket_store`, `peer_grant_store`, `auth`
4. `ticket_store` → SQLite (rusqlite), `ticket_policy` for constraint parsing
5. `peer_api` → `peer_grant_store`, `trusted_peers`, `auth`

### Module Architecture

1. Handler Layer: `src/handlers/shares.rs`, `src/handlers/tickets.rs`, `src/handlers/entitlements.rs`
2. Service/Orchestration: `src/handlers/join_pipeline.rs` (join flow orchestration)
3. Store Layer: `src/ticket_store.rs` (tickets + entitlements + grants), `src/trusted_peers.rs`
4. Policy Layer: `src/ticket_policy.rs` (Cedar policy generation + evaluation)
5. Network Protocol: `src/entitlement_claim.rs` (ALPN-based cross-peer claiming)
6. Auth Layer: `src/auth.rs` (transport-level peer whitelist)

## Operations

### Ticket Issuance Flow

1. Responsibility: Issue a new ticket granting read or write access to a shared folder
2. Entry point: `POST /api/shareTicket` → `share_ticket` handler
3. Steps:
   - Generate iroh DocTicket from document namespace
   - Insert `StoredIssuedTicket` (status: Pending, use_count: 0)
   - Generate Cedar permit policy via `TicketPolicyEngine::generate_permit_policy()`
   - Create N entitlements (configurable `entitlement_count`) with UUID IDs
   - Generate per-entitlement Cedar policies
   - Store all artifacts atomically
4. Constraints: Only share owners can issue tickets

### Local Join Flow

1. Responsibility: Join a share using a ticket that exists on this node
2. Entry point: `POST /api/shareJoin` → `share_join` handler → `join_pipeline`
3. Steps:
   - Lookup ticket by string → validate status (must be Pending)
   - Evaluate ticket Cedar policy with JoinContext (current_timestamp, use_count)
   - Validate entitlement: exists, belongs to ticket, not revoked/expired
   - Evaluate entitlement Cedar policy
   - Import doc + start sync (delegate to sync/ module)
   - Claim entitlement atomically (bind grantee, increment use_count)
   - Upsert peer grants for ticket nodes
   - Whitelist all ticket nodes in auth + trusted_peers
   - Record joined_ticket

### Foreign Join Flow

1. Responsibility: Join a share using a ticket from a different peer
2. Entry point: Same as local, but ticket not found locally
3. Steps:
   - Open EntitlementClaimALPN stream to ticket node(s)
   - Send `EntitlementClaimRequest` (ticket string + entitlement_id)
   - Ticket node validates + claims atomically + creates grant + whitelists joiner
   - Receive `EntitlementClaimResponse`
   - On success: continue with imported doc
   - On failure: try next ticket node or return 403

### Ticket Revocation

1. Responsibility: Revoke a pending ticket, preventing future joins
2. Entry point: `POST /api/tickets/revoke` → `ticket_revoke` handler
3. Steps:
   - Validate ticket exists and status is Pending
   - Update status → Revoked
   - Append Cedar forbid policy
   - Cascade: revoke all pending entitlements for this ticket

### Peer Revocation

1. Responsibility: Remove a peer's access across all shares
2. Entry point: `POST /api/peers/revoke` → `peer_revoke` handler
3. Steps:
   - Remove from trusted_peers
   - Revoke all peer grants via `revoke_peer_grants()`
   - Remove from auth whitelist

## Norms

Include from `spdd/template/backend-norms.md`:

- Zero clippy warnings, cargo fmt enforced
- Handlers are thin HTTP adapters
- Services return `Result<T, AppError>`
- Integration tests with real FS (TempDir)
- SQLite persistence via rusqlite with inline migrations

Subsystem-specific:

- Ticket IDs use sequence format: `ticket-{seq}`
- Entitlement IDs use UUIDs
- Cedar policies stored as text in SQLite; evaluated at join time
- TicketConstraint enum is `#[non_exhaustive]` for forward compatibility
- Timestamps in RFC3339 format throughout

## Safeguards

Include from `spdd/template/global-safeguards.md` plus:

1. **First-claim-wins invariant**: Entitlement binding must be atomic — no race conditions between concurrent claimers
2. **Forbid overrides permit**: Cedar forbid policies always take precedence over permits (used for revocation)
3. **Cascade consistency**: Revoking a ticket must cascade to all pending entitlements
4. **Grant independence**: Peer grants survive ticket/entitlement revocation — explicit grant revocation required
5. **Idempotent re-claim**: Same node re-claiming same entitlement returns OK, not error
6. **Status guard**: Only Pending tickets/entitlements can be modified (constraints, policy updates)
7. **Transport vs application separation**: auth.rs (whitelist) must not contain business logic; peer_grant_store must not contain transport logic
8. **No sensitive data in errors**: Cedar policy text must not appear in HTTP error responses
9. **Payload limit**: EntitlementClaimALPN messages capped at 64 KiB
