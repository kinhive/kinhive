# Share & Join Subsystem — Baseline REASONS Canvas

## Requirements

Manage P2P shared folder lifecycle from creation through joining:

- Create shared folders backed by iroh documents with filesystem watching
- List all local shares with metadata (name, capability, root path)
- Issue tickets granting read/write access to specific shares
- Orchestrate an 8-step join pipeline supporting both local and foreign ticket flows
- Handle root path setup (write: from doc metadata, read: user-specified download target)
- Remove shares with cascade cleanup (ticket revocation, watcher stop)
- Track sync progress for read-only mirror joins

Scope boundaries:

- Share CRUD and metadata management
- Join pipeline orchestration (validation → import → sync → trust → consume → finalize)
- Root path validation and setup
- Iroh document lifecycle (create, import, sync, share)
- Out of scope: ticket/entitlement internals (see ticket-permissions canvas), reconciliation logic (reconciler.rs), mirror persistence details (mirror_state.rs)

## Entities

```mermaid
classDiagram
direction TB

class Share {
    +id: String
    +name: Option~String~
    +created_at: Option~String~
    +root_path: Option~String~
    +capability: String
}

class ShareCreateInput {
    +name: String
    +root_path: Option~String~
}

class ShareTicketInput {
    +doc_id: String
    +mode: String
    +expires_at: Option~String~
    +constraints: Option~TicketConstraints~
    +entitlement_count: u32
}

class ShareJoinInput {
    +ticket: String
    +root_path: Option~String~
    +entitlement_id: String
}

class ShareRemoveInput {
    +share_id: String
}

class ValidatedLocalTicket {
    +record: StoredIssuedTicket
    +already_bound: bool
    +consumer_peer_id: String
}

class ValidatedEntitlement {
    +entitlement: StoredEntitlement
    +requester_node_id: String
}

class ImportedDoc {
    +doc: Doc
    +capability: String
    +ticket_peer_ids: Vec~String~
}

class AppState {
    +endpoint: Endpoint
    +docs: Arc~DocsApi~
    +blobs: BlobsStore
    +watchers: WatcherManager
    +auth: AuthHook
    +mirror_state: Arc~MirrorStateStore~
    +read_sync: Arc~ReadSyncManager~
    +trusted_peers: Arc~TrustedPeersStore~
    +ticket_store: Arc~SqliteTicketStore~
    +policy_engine: Arc~TicketPolicyEngine~
    +activity_store: Arc~Mutex~ActivityStore~~
    +ticket_seq: Arc~AtomicU64~
}

Share "1" -- "1" Doc : backed by iroh document
ShareCreateInput --> Share : creates
ShareJoinInput --> ImportedDoc : triggers join
ValidatedLocalTicket --> ImportedDoc : validated then imported
ValidatedEntitlement --> ImportedDoc : claimed then imported
AppState "1" -- "*" Share : manages
```

## Approach

1. **Iroh Document Integration**:
   - Each share maps 1:1 to an iroh NamespaceId (document)
   - Metadata stored as doc entries (`meta:name`, `meta:createdAt`, `meta:rootPath`)
   - Files stored as `file:<relative_path>` entries; sizes tracked in `meta:file:<path>`
   - 0-byte file sentinel `\x00` handles empty files in blob storage

2. **8-Step Join Pipeline**:
   - Decomposed into clear pipeline stages in `join_pipeline.rs`
   - Steps 1-2: Local validation (ticket + entitlement Cedar policies)
   - Step 3: Foreign claim (RPC to ticket issuer if not local)
   - Step 4: Import document + start sync + trust bootstrap
   - Steps 5-8: Record grants, setup root path, consume ticket, finalize

3. **Dual-Mode Root Path Handling**:
   - Write capability: root_path read from doc metadata (set by share creator)
   - Read capability: root_path specified by joiner (download target), validated, persisted to mirror_state

4. **Error handling with AppError enum**:
   - Share not found → 404
   - Invalid path → 400
   - Policy denied → 403
   - Import timeout (10s) → 408

## Structure

### Module Architecture

1. Handler Layer: `src/handlers/shares.rs` — Share CRUD + ticket issuance + join entry point
2. Pipeline: `src/handlers/join_pipeline.rs` — 8-step join orchestration (utility module, not a service)
3. Ticket Handlers: `src/handlers/tickets.rs` — Ticket list/revoke management
4. Entitlement Handlers: `src/handlers/entitlements.rs` — Entitlement list/revoke
5. Stores: `src/ticket_store.rs`, `src/mirror_state.rs`, `src/trusted_peers.rs`
6. Watcher: `src/fs/` — Filesystem watching for write-capable shares
7. Sync: `src/sync/` — Read-only mirror sync lifecycle

### Dependencies

1. `shares.rs` → `ticket_store`, `ticket_policy`, `join_pipeline`, `watchers`, `activity_store`
2. `join_pipeline` → `ticket_store`, `entitlement_claim`, `auth`, `trusted_peers`, `peer_grant_store`, `mirror_state`, `read_sync`, `watchers`
3. All handlers → `AppState` (injected via axum `State` extractor)
4. `join_pipeline` steps are standalone async functions taking `&AppState` + step-specific inputs

### Key Architectural Decision

- **No explicit service layer**: Business logic lives in handlers and `join_pipeline` module-level functions
- Handlers access stores directly through `AppState`
- `join_pipeline` is a decomposition of the join handler, not a separate service

## Operations

### Share Create

1. Responsibility: Create a new shared folder backed by an iroh document
2. Entry point: `POST /api/shareCreate` → `share_create` handler
3. Steps:
   - Validate `root_path` against `RootPathPurpose::ShareSource`
   - Create iroh doc via `state.docs.create()`
   - Write metadata entries: `meta:name`, `meta:createdAt`, `meta:rootPath`
   - Start filesystem watcher if `root_path` provided
   - Record `ShareCreated` activity
4. Returns: `Share` with Write capability

### Share List

1. Responsibility: Enumerate all local shares with metadata
2. Entry point: `GET /api/sharesList` → `shares_list` handler
3. Steps:
   - Stream `state.docs.list()` to iterate namespaces
   - For each: read metadata via `read_doc_string_key()`
   - Map iroh `CapabilityKind` to "Write"/"Read" string
4. Returns: `Vec<Share>`

### Share Remove

1. Responsibility: Delete a share with cascade cleanup
2. Entry point: `POST /api/shareRemove` → `share_remove` handler
3. Steps:
   - Open doc to verify existence
   - Revoke all pending issued tickets → cascades to entitlements
   - Stop filesystem watcher
   - Record `ShareRemoved` activity
4. Returns: Empty `{}`

### Join Pipeline (8 steps)

1. Responsibility: Orchestrate joining a share via ticket
2. Entry point: `POST /api/shareJoin` → `share_join` → `join_pipeline` functions
3. Pipeline steps:
   - Step 1: `validate_local_ticket` — Lookup by ticket string, check status, evaluate Cedar policy
   - Step 2: `validate_entitlement` — Verify entitlement belongs to ticket, evaluate Cedar policy
   - Step 3: `claim_remote_entitlement` — RPC to issuer if not local
   - Step 4: `import_and_start_sync` — Import doc, start sync, whitelist + trust peers (10s timeout)
   - Step 5: `record_peer_grants` — Upsert (peer_id, share_id) grants
   - Step 6: `setup_root_path` — Write: from metadata + watcher; Read: from input + mirror_state + sync worker
   - Step 7: `consume_local_ticket` — Bind consumer, increment use_count, auto-claim if maxed
   - Step 8: `finalize_join` — Claim entitlement, record joined_ticket, activity event
4. Returns: `Share` with capability and root_path

### Ticket Issuance

1. Responsibility: Generate access ticket for a share
2. Entry point: `POST /api/shareTicket` → `share_ticket` handler
3. Steps:
   - Open share doc, generate iroh DocTicket
   - Create `StoredIssuedTicket` with Cedar permit policy
   - Create N entitlements (configurable) with per-entitlement policies
   - Record `TicketIssued` activity
4. Returns: `TicketResponse` with ticket string + entitlements

### Sync Progress Query

1. Responsibility: Report sync progress for a share
2. Entry point: `GET /api/shareSyncProgress` → `share_sync_progress` handler
3. Steps:
   - Query `read_sync` manager for progress data
   - Query `mirror_state` for entry counts and sizes
4. Returns: `ShareSyncProgressResponse`

## Norms

Include from `spdd/template/backend-norms.md`:

- Zero clippy warnings, cargo fmt enforced
- Handlers are thin HTTP adapters
- Integration tests with real FS (TempDir)
- SQLite persistence via rusqlite

Subsystem-specific:

- Share IDs are iroh NamespaceId strings (not sequential)
- Metadata stored as doc key-value entries, not separate SQL tables
- Join pipeline steps are standalone async functions, not methods on a struct
- Document import has a 10-second hard timeout
- Root path validation uses `RootPathPurpose` enum to distinguish source vs target

## Safeguards

Include from `spdd/template/global-safeguards.md` plus:

1. **Share-ticket cascade**: Removing a share must revoke all pending tickets and their entitlements
2. **Import timeout**: Document import must fail after 10 seconds, not hang indefinitely
3. **Root path purpose validation**: Write shares read path from doc metadata; read shares take path from user input — never mix these
4. **Watcher lifecycle**: Creating a write share starts a watcher; removing a share stops it — no orphan watchers
5. **0-byte sentinel**: Empty files stored as `\x00` byte in iroh blobs — consumers must handle this
6. **Pipeline atomicity**: If any join step fails after import, cleanup should prevent partially-joined state
7. **No service layer bypass**: All share operations go through handlers; stores are not exposed to HTTP directly
8. **Activity tracking**: All share lifecycle events (create, remove, join, ticket issue) must record activity
