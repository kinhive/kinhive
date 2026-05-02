# Share Permissions & File Operations Analysis

## Executive Summary

The system implements a **ticket-based capability model** for sharing, where read-only (Read) vs read-write (Write) permissions are encoded at the document namespace level. However, **per-request enforcement at the API layer is not yet implemented** — this is listed as an open task in `todo.md`.

---

## 1. File-Writing/Modification Operations Exposed on Shares

### Current State: Capability Flag Only

The system currently exposes **no file-writing operations** through the HTTP API. Instead:

- **Ticket Generation** (`shareTicket` endpoint):
  - Accepts `mode: "Read" | "Write"`
  - Returns a `DocTicket` string containing the embedding namespace capability
  - The capability is embedded by Iroh at the protocol level, not enforced by app handlers

- **Metadata Writing** (Internal only):
  - `share_create` writes metadata keys to the doc:
    - `meta:name` (share name)
    - `meta:createdAt` (RFC3339 timestamp)
    - `meta:rootPath` (optional filesystem path for watcher startup)
  - These writes happen only during share creation, with the creator as author
  - No user-facing endpoint for modifying share contents

- **Filesystem Watcher** (Side-effect based):
  - When a Write-capability share is joined, a watcher may start on the `rootPath`
  - Changes to the filesystem are reportedly synced to the document (implementation detail)
  - File modifications are **not API-driven**; they're filesystem-driven

### Missing: Per-Request Write Enforcement

From `docs/01-content-sharing.md` (Design document):

> **Status: Design document — not yet implemented.** The features described here (per-peer R/O vs R/W enforcement) have no current backend implementation. The backend supports creating shares and generating tickets, but per-request permission enforcement and CRDT merge are not built yet.

From `todo.md`:

```
- [ ] Share permissions model: R/O vs R/W enforcement at the API layer
      (beyond the ticket capability flag). Currently `shareTicket` accepts
      `mode` but there is no server-side enforcement per request.
```

---

## 2. How System Tracks Read-Only vs Read-Write Capability

### The Capability Hierarchy

```
┌─────────────────────────────────────────────────────────────┐
│ Capability Model (Three Levels of Enforcement)              │
├─────────────────────────────────────────────────────────────┤
│ 1. DOCUMENT LEVEL (iroh_docs)                              │
│    ├─ iroh_docs::CapabilityKind::Read                      │
│    └─ iroh_docs::CapabilityKind::Write                     │
│       └─ Embedded inside DocTicket::capability field       │
│                                                              │
│ 2. CONNECTION LEVEL (AuthHook)                              │
│    ├─ Peer whitelist (EndpointId set)                      │
│    └─ Per-ALPN enforcement (Docs, Blobs, Gossip)          │
│       └─ Blocks unknown peers at network layer             │
│                                                              │
│ 3. API RESPONSE LEVEL (HTTP)                                │
│    ├─ Share struct includes capability: String             │
│    └─ Frontend UI conditionally shows buttons              │
│       └─ NO validation of Write attempts                   │
└─────────────────────────────────────────────────────────────┘
```

### Backend Tracking: `AppState` + `DocsApi`

[lib.rs lines 234-244](packages/backend/src/lib.rs)

```rust
#[derive(Serialize)]
pub struct Share {
    pub id: String,
    pub name: Option<String>,
    #[serde(rename = "createdAt")]
    pub created_at: Option<String>,
    #[serde(rename = "rootPath")]
    pub root_path: Option<String>,
    pub capability: String,  // "Read" or "Write"
}
```

**How capability is tracked:**

1. **At Import** (`share_join` handler):
   - Input: `DocTicket` containing embedded `iroh_docs::Capability`
   - Iroh internally stores the capability on the document namespace
   - Handler extracts capability from ticket and returns to client:
     ```rust
     let capability = match ticket.capability {
         iroh_docs::Capability::Write(_) => "Write",
         iroh_docs::Capability::Read(_) => "Read",
     };
     ```

2. **At List Time** (`shares_list` handler):
   - [lib.rs lines 249-275](packages/backend/src/lib.rs)
   - Iroh's `DocsApi::list()` returns stream of `(doc_id, CapabilityKind)`
   - Handler converts stored capability to JSON string:
     ```rust
     let capability_str = match capability {
         iroh_docs::CapabilityKind::Write => "Write".to_string(),
         iroh_docs::CapabilityKind::Read => "Read".to_string(),
     };
     ```

3. **At Generation** (`share_ticket` handler):
   - [lib.rs lines 327-356](packages/backend/src/lib.rs)
   - Input mode parameter (`mode: "Read" | "Write"`) translates to Iroh's `ShareMode`:

     ```rust
     let mode = match input.mode.as_str() {
         "Write" => iroh_docs::api::protocol::ShareMode::Write,
         _ => iroh_docs::api::protocol::ShareMode::Read,
     };

     let ticket = doc.share(mode, ...).await.unwrap();
     ```

**Storage:** Capabilities are stored persistently by Iroh in the docs namespace store (`.data/iroh/docs/`). The app never persists capability separately.

---

## 3. State/Context Available During API Requests

### `AppState` - Shared Context

[lib.rs lines 28-35](packages/backend/src/lib.rs)

```rust
#[derive(Clone)]
pub struct AppState {
    pub endpoint: Endpoint,              // Iroh QUIC endpoint (network stack)
    pub docs: Arc<DocsApi>,              // Document API (list, open, create)
    pub blobs: BlobsStore,               // Content-addressed blob storage
    pub watchers: WatcherManager,        // Filesystem watchers for shares
    pub auth: AuthHook,                  // Peer whitelist + strict mode flag
    pub trusted_peers: Arc<TrustedPeersStore>,  // Persistent peer list
}
```

Every HTTP handler receives: `State(state): State<Arc<AppState>>`

### Handler Request Context

**HTTP level** (what handlers see):

- Standard Axum request extractors (no custom auth middleware currently)
- No authentication header or session token
- No per-request identity

**Network level** (what Iroh has):

- When a peer connects, `AuthHook::after_handshake(conn: ConnectionInfo)` fires:

  ```rust
  // From auth.rs lines 100-155
  let remote_id = conn.remote_id();  // Peer's EndpointId
  let alpn = conn.alpn();             // Protocol (docs, blobs, gossip)

  // Check if peer is whitelisted (if strict mode)
  let ok = self.is_allowed(&remote_id);
  ```

- Connection-level auth happens **before** any document operations

**Document level** (what Iroh enforces):

- When a document is opened, Iroh carries the capability in-memory
- Any document operation (read, write, sync) inherits that capability
- Write operations are rejected by Iroh if capability is Read-only

### Context Missing for Per-Request Enforcement

**What's NOT available:**

- No HTTP-layer authentication (no JWT, bearer token, API key)
- No request-level context about which peer initiated the HTTP call
- No mapping of HTTP session to network peer identity
- No per-request permission check before document operations

**Example gap:**

```rust
// Current code:
async fn share_ticket(
    State(state): State<Arc<AppState>>,
    Json(input): Json<ShareTicketInput>,
) -> Json<serde_json::Value> {
    let doc_id = iroh_docs::NamespaceId::from_str(&input.doc_id).unwrap();
    let doc = state.docs.open(doc_id).await.unwrap().unwrap();

    // NO CHECK: Does the requester have Write capability?
    // If they sent mode="Write", does the doc's stored capability allow it?

    let mode = match input.mode.as_str() {
        "Write" => iroh_docs::api::protocol::ShareMode::Write,  // ⚠️ Unrestricted
        _ => iroh_docs::api::protocol::ShareMode::Read,
    };

    let ticket = doc.share(mode, ...).await.unwrap();  // Always succeeds
    Json(serde_json::json!({ "ticket": ticket.to_string() }))
}
```

---

## 4. Authorization Flow Diagram

```
┌─────────────────────────────────────────────────────────────────────────┐
│ ALICE (Creator) → generates DocTicket(Write) with her key               │
└────────────────────────┬────────────────────────────────────────────────┘
                         │
                    [Out-of-band]
                      (QR, email, ...)
                         │
              ┌──────────┴──────────┐
              │                     │
         ┌────▼─────┐          ┌────▼─────┐
         │  BOB     │          │  CAROL   │
         │ (Read)   │          │ (Write)  │
         └──────────┘          └──────────┘
              │                     │
    ┌─────────│─────────┐   ┌──────│──────────┐
    │ shareJoin(ticket) │   │shareJoin(tick │
    │  [1] Iroh imports │   │  [1] Iroh imp │
    │      capability   │   │      capab... │
    │  [2] AuthHook     │   │  [2] AuthHook │
    │      whitelists   │   │      whitelts │
    │      alice_id     │   │      alice_id │
    └─────────┬─────────┘   └───────┬───────┘
              │                     │
    Doc stored internally:  Doc stored internally:
    capability: Read        capability: Write
    namespace_uri: ...      namespace_uri: ...

┌──────────────┴──────────────────────────────────────┐
│ LATER: Bob/Carol connect to Alice's endpoint        │
├──────────────┬──────────────────────────────────────┤
│              │                                       │
│ [Network]    │ AuthHook.after_handshake:           │
│ ────────     │   ✅ is_allowed(bob_id) → in list   │
│              │   ✅ is_allowed(carol_id) → in list │
│              │   Connections established            │
│              │                                       │
│ [Sync]       │ Iroh document sync:                  │
│ ────────     │   Bob carries Read → only reads      │
│              │   Carol carries Write → can write    │
│              │                                       │
│ [HTTP API]   │ shareTicket({docId, mode}):         │
│ ────────     │   ❌ NO CHECK for requester cap     │
│              │   ⚠️  Always generates ticket       │
│              │                                       │
└──────────────┴──────────────────────────────────────┘
```

---

## 5. Frontend Integration

### Type Definitions

[web/src/client/types.ts](packages/web/src/client/types.ts)

```typescript
export type ShareCapability = "Read" | "Write";

export interface ShareItem {
	id: string;
	name: string | null;
	createdAt: string | null;
	rootPath: string | null;
	capability: ShareCapability;
}
```

### API Client

[web/src/client/api.ts lines 1-47](packages/web/src/client/api.ts)

```typescript
export interface Share {
	id: string;
	name: string | null;
	createdAt: string | null;
	rootPath: string | null;
	capability: "Read" | "Write";
}

export const trpcClient = {
	sharesList: {
		query: () => rpcFetch("sharesList", "GET") as Promise<Share[]>,
	},
	shareTicket: {
		mutate: (input: { docId: string; mode: "Read" | "Write" }) =>
			rpcFetch("shareTicket", "POST", input) as Promise<{ ticket: string }>,
	},
	shareJoin: {
		mutate: (input: { ticket: string }) =>
			rpcFetch("shareJoin", "POST", input) as Promise<Share>,
	},
};
```

### UI Behavior

[web/src/client/components/ShareDetails.ripple lines 1-100](packages/web/src/client/components/ShareDetails.ripple)

- Displays current share's capability
- Allows generating Read tickets for any share
- **Conditionally** shows "Generate Write Ticket" button only if share has `capability === 'Write'`
  ```ripple
  if (@share.capability === 'Write') {
    <button onclick={() => generateTicket('Write')}>
      {'Generate Write Ticket'}
    </button>
  }
  ```
- **Frontend-only enforcement**: Button is hidden, but API has no backend validation

---

## Key Findings Summary

| Aspect                   | Current State                  | Notes                                                                                   |
| ------------------------ | ------------------------------ | --------------------------------------------------------------------------------------- |
| **Write Operations**     | Not exposed via API            | Only metadata writes during share creation. Filesystem watcher handles content syncing. |
| **Capability Encoding**  | `iroh_docs::CapabilityKind`    | Read/Write stored by Iroh at namespace level; returned as string in HTTP responses.     |
| **Connection Auth**      | `AuthHook` with peer whitelist | Network-layer defense; blocks unknown peers in strict mode.                             |
| **Per-Request Check**    | ❌ Missing                     | No validation of `mode` parameter against stored capability.                            |
| **Frontend Enforcement** | UI-only                        | Button hidden for Read-only shares, but API doesn't validate.                           |
| **Persistent Storage**   | Iroh docs store                | Capabilities managed entirely by Iroh; app has no separate auth DB.                     |

---

## Design Intent (From Docs)

From `docs/01-content-sharing.md`:

- Users should be able to **revoke** tickets and access retroactively (not yet implemented)
- Per-directory permissions should be enforceable at write-time
- Multi-author CRDT merging requires additional design (branch strategy)

**Next Steps (per `todo.md`):**

- [ ] Add server-side validation of `shareTicket` mode against actual capability
- [ ] Implement ticket revocation mechanism
- [ ] Design and build CRDT merge strategy for multi-author edits
