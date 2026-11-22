# E2E Sync Flow: Owner-to-Joiner File Sync via Space Invite

> Full operational trace of sync between two peers (Node A = owner, Node B = joiner via Space Invite).
>
> Updated: November 2026 — refreshed against the iroh 1.4 interim stack (ALPN name, watcher/read-sync timers, snapshot schema, and claim events).

## Overview

This document traces **every step** the application performs when Node B joins Node A's share via a Space Invite, and files sync from owner to joiner. It covers HTTP handlers, QUIC transport, Iroh CRDT sync, filesystem watchers, reconciliation, the entitlement-claim ALPN protocol, and event emission.

**Key architectural facts:**

- All joins are **read-only** (invites always create Read capability)
- Sharing uses **Space Invites** (`kinhive1_...`) not raw DocTickets
- State mutations flow through **domain events** → **reducers** → **projection caches**
- Per-space **directional trust** is emitted at join time (SpaceTrustGranted)

---

## Diagram 1: High-Level Sequence

```mermaid
sequenceDiagram
    participant Test as Test Harness
    participant A_HTTP as Node A (HTTP)
    participant A_Iroh as Node A (Iroh)
    participant A_FS as Node A (FS/Watcher)
    participant B_HTTP as Node B (HTTP)
    participant B_Iroh as Node B (Iroh)
    participant B_FS as Node B (FS/Watcher)

    Note over Test,B_FS: Phase 1 — Create Share on Node A
    Test->>A_HTTP: POST /api/shareCreate {name, rootPath}
    A_HTTP->>A_Iroh: docs.create() → NamespaceId
    A_HTTP->>A_Iroh: docs.author_create() → per-space AuthorId
    A_HTTP->>A_FS: start watcher + read-sync

    Note over Test,B_FS: Phase 2 — Create Space Invite
    Test->>A_HTTP: POST /api/invites/create {spaceId, linkTtlSecs}
    A_HTTP->>A_Iroh: doc.share(Read) → DocTicket (internal)
    A_HTTP-->>Test: {invite: "kinhive1_...", entitlementId}

    Note over Test,B_FS: Phase 3 — Cross-Whitelist (test-only)
    Test->>A_Iroh: auth.allow(B.node_id)
    Test->>B_Iroh: auth.allow(A.node_id)

    Note over Test,B_FS: Phase 4 — Redeem Invite on Node B
    Test->>B_HTTP: POST /api/invites/redeem {invite: "kinhive1_...", rootPath}
    B_HTTP->>B_HTTP: Parse SpaceInvite → space_id, entitlement_id, source_nodes
    B_HTTP->>B_HTTP: Build DocTicket(Read, namespace_id, nodes)
    B_HTTP->>A_Iroh: QUIC/ALPN "/kinhive/entitlement-claim/1"
    A_Iroh-->>B_HTTP: {ok: true, shareId, capability}
    B_HTTP->>B_Iroh: docs.import(ticket) → Doc
    B_Iroh->>A_Iroh: doc.start_sync(nodes) [QUIC CRDT]
    B_HTTP->>B_FS: start read-sync background

    Note over Test,B_FS: Phase 5 — Node A Writes File (owner writes)
    Test->>A_FS: fs::write("hello.txt", "hello world")
    A_FS->>A_Iroh: doc.set_bytes(author, "file:hello.txt", bytes)
    A_Iroh->>B_Iroh: QUIC CRDT sync (background)

    Note over Test,B_FS: Phase 6 — Node B Read-Sync Pulls
    B_Iroh-->>B_FS: read-sync loop wakes (6s interval)
    B_FS->>B_Iroh: Query doc for "file:*" entries
    B_FS->>B_Iroh: blobs.get_bytes(hash)
    B_FS->>B_FS: fs::write(root_b/"hello.txt", bytes)

    Note over Test,B_FS: Phase 7 — Verification
    Test->>B_FS: poll: root_b/"hello.txt".exists()?
    B_FS-->>Test: file content == "hello world" ✓
```

---

## Diagram 2: Share Creation (Phase 1) — Internal Detail

```mermaid
flowchart TD
    A[POST /api/shareCreate] --> B[share_create handler]
    B --> C[create_share service]
    C --> D["docs.create() → Doc + NamespaceId"]
    C --> E["docs.author_create() → AuthorId"]
    C --> F["mirror_state.upsert_space_author(share_id, author_id)"]
    C --> G["doc.set_bytes(author, 'meta:name', name)"]
    C --> H["doc.set_bytes(author, 'meta:createdAt', timestamp)"]
    C --> I[start_bidirectional_sync]
    I --> J["watchers.start_watcher(doc_id, root_path)"]
    I --> K["start_read_sync_background(doc_id, root_path)"]
    J --> L{"notify available?"}
    L -->|Yes| M[OS-native debounced watcher<br/>500ms debounce, max 100 events]
    L -->|No| N[Polling fallback<br/>10s base → 120s max adaptive]
    J --> O["full_scan(root_path)"]
    O --> P["Walk dir → ingest existing files"]
    C --> Q["activity.record(ShareCreated)"]
    C --> R["Return Share{id, name, root_path, capability:Write}"]

    style D fill:#e1f5fe
    style E fill:#e1f5fe
    style G fill:#e1f5fe
    style H fill:#e1f5fe
```

---

## Diagram 3: Invite Creation (Phase 2) — Event-Sourced

```mermaid
flowchart TD
    A["POST /api/invites/create {spaceId, linkTtlSecs}"] --> B[invite_create handler]
    B --> C[invite_service::create_invite]
    C --> D["Delegate to issue_ticket(Read)"]
    D --> E["doc.share(Read, RelayAndAddresses)"]
    E --> F["DocTicket{namespace_id, nodes[], Read}"]
    D --> G["Generate Cedar policy<br/>(ticket_id, share_id, constraints)"]
    D --> H{"Existing ticket for space?"}
    H -->|"Pending"| I["Return existing entitlement"]
    H -->|"Claimed/Expired"| J["Emit TicketEvent::ReIssued"]
    H -->|"None"| K["Emit TicketEvent::Issued"]
    J --> L["Emit TicketEvent::EntitlementCreated"]
    K --> L
    L --> M["emit_strict() → events table + projection cache"]
    C --> N["Build SpaceInvite{space_id, entitlement_id, source_nodes}"]
    N --> O["Serialize: kinhive1_ + BASE32_NOPAD(JSON)"]
    C --> P["Return CreatedInvite{invite_string, entitlement_id}"]

    style M fill:#e8f5e9
    style J fill:#e8f5e9
    style K fill:#e8f5e9
    style L fill:#e8f5e9
```

**Invite string format:** `kinhive1_<BASE32_NOPAD(JSON)>`

```json
{
	"space_id": "<NamespaceId hex>",
	"entitlement_id": "<UUID>",
	"source_nodes": [
		{ "node_id": "<Ed25519 pubkey>", "relay_url": "https://..." }
	]
}
```

---

## Diagram 4: Invite Redemption (Phase 4) — Full Pipeline

```mermaid
flowchart TD
    A["POST /api/invites/redeem<br/>{invite: 'kinhive1_...', rootPath}"] --> B[invite_redeem handler]
    B --> C[invite_service::redeem_invite]

    C --> S1["Step 1: Parse SpaceInvite<br/>Decode BASE32 → space_id, entitlement_id, source_nodes"]
    S1 --> S2["Step 2: Build DocTicket<br/>Capability::Read(namespace_id) + EndpointAddrs from source_nodes"]
    S2 --> S3

    S3["Step 3: claim_remote_entitlement()"]
    S3 --> S3a["Connect to source node via QUIC"]
    S3a --> S3b["Open ALPN '/kinhive/entitlement-claim/1'"]
    S3b --> S3c["Send {ticket_str, entitlement_id}"]
    S3c --> S3d{"Source validates:<br/>ticket + entitlement valid?<br/>not claimed by another node?<br/>ticket + Cedar policies allow?"}
    S3d -->|OK| S3e["Source responds {ok: true, shareId, capability}"]
    S3d -->|Fail| S3f["Source responds {ok: false, error}"]

    S3e --> S4["Step 4: import_and_start_sync()"]
    S4 --> S4a["auth.allow(source.node_id)"]
    S4a --> S4b["docs.import(ticket) timeout: 10s"]
    S4b --> S4c["doc.start_sync(nodes)<br/>→ QUIC CRDT handshake"]

    S4c --> S5["Step 5: record_peer_grants()"]
    S5 --> S5a["Emit PeerEvent::GrantCreated"]
    S5 --> S5b["Emit TrustEvent::SpaceTrustGranted<br/>{can_discover, can_sync_from}"]
    S5 --> S5c["emit_strict() → event log + projections"]

    S5c --> S6["Step 6: setup_root_path()"]
    S6 --> S6a["Always Read (invite model)"]
    S6a --> S6b["upsert_read_mirror_root()"]
    S6b --> S6c["start_read_sync_background()"]

    S6c --> S7["Step 7: finalize_join()"]
    S7 --> S7a["Insert joined_tickets row<br/>(not event-sourced — local record)"]
    S7a --> S7b["activity.record(ShareJoined)"]
    S7b --> S7c["Return Share{id, capability:Read, root_path}"]

    style S3 fill:#fff3e0
    style S3b fill:#fff3e0
    style S4b fill:#e1f5fe
    style S4c fill:#e1f5fe
    style S5a fill:#e8f5e9
    style S5b fill:#e8f5e9
    style S5c fill:#e8f5e9
```

---

## Diagram 5: File Write → Iroh Doc Ingestion (Owner Side)

```mermaid
flowchart TD
    A["fs::write(root_a/hello.txt, 11 bytes)"]
    A --> B{"Detection method"}

    B -->|"notify (preferred)"| C["OS inotify/FSEvents<br/>500ms debounce"]
    B -->|"polling (fallback)"| D["Next poll tick (10s)<br/>dir mtime changed → re-read children<br/>stat() → new file detected"]

    C --> E[Watcher event loop receives batch]
    D --> E

    E --> F["ingest_file(hello.txt)"]
    F --> G["Read file bytes (11 bytes, non-empty)"]
    G --> H{"Empty file?"}
    H -->|"size == 0"| I["Sentinel: write 0x00 byte"]
    H -->|"size > 0"| J["Use raw bytes"]

    J --> K["Resolve per-space AuthorId<br/>mirror_state.get_space_author(share_id)"]
    K --> L["doc.set_bytes(author, 'file:hello.txt', bytes)<br/>→ Iroh hashes content, stores blob"]
    L --> M["doc.set_bytes(author, 'meta:file:hello.txt',<br/>{size: 11, mtimeMs: timestamp})"]
    M --> N["Get content hash from doc entry"]
    N --> O["mirror_state.upsert_entry(<br/>share_id, 'hello.txt',<br/>PathKind::Mirrored, hash, revision)"]
    O --> P["Update in-memory file_states cache"]

    style K fill:#e1f5fe
    style L fill:#e1f5fe
    style M fill:#e1f5fe
```

---

## Diagram 6: QUIC CRDT Sync — Iroh Protocol

```mermaid
sequenceDiagram
    participant A_Doc as Node A<br/>(Iroh Doc — Write replica)
    participant QUIC as QUIC Transport<br/>(iroh-net)
    participant B_Doc as Node B<br/>(Iroh Doc — Read replica)

    Note over A_Doc,B_Doc: After A writes "file:hello.txt" to its local doc replica

    A_Doc->>QUIC: Namespace sync message<br/>(new entries since last sync)
    QUIC->>B_Doc: Deliver via QUIC stream

    Note over B_Doc: B's doc replica now has<br/>"file:hello.txt" entry<br/>(hash pointer to blob)

    B_Doc->>QUIC: Request blob by hash<br/>(iroh-blobs protocol)
    QUIC->>A_Doc: Blob request
    A_Doc-->>QUIC: Blob data (11 bytes)
    QUIC-->>B_Doc: Deliver blob

    Note over B_Doc: B now has both the<br/>doc entry AND the blob data<br/>in its local store
```

**Protocol stack:**

| Layer     | Protocol         | Purpose                                              |
| --------- | ---------------- | ---------------------------------------------------- |
| Transport | QUIC (UDP)       | Reliable, multiplexed, encrypted connections         |
| Identity  | iroh 1.x         | Node IDs (Ed25519 public keys), relay discovery      |
| Documents | iroh-docs (CRDT) | Replicate key-value namespace entries                |
| Blobs     | iroh-blobs       | Content-addressed blob transfer (hash → bytes)       |
| Auth      | Custom ALPN      | `/kinhive/entitlement-claim/1` handshake before join |

---

## Diagram 7: Read-Sync Loop — B Pulls A's Changes (Phase 6)

```mermaid
flowchart TD
    A["Read-sync background task wakes<br/>(every 3 seconds)"]
    A --> B["sync_read_mirror_once()"]

    B --> C["Phase: discovering-local-state"]
    C --> D["Walk root_b directory<br/>→ find pre-existing files<br/>→ mark as LocalExtra"]

    D --> E["Phase: fetching-manifest"]
    E --> F["Query doc: key_prefix('file:')<br/>→ single_latest_per_key()"]
    F --> G["Build incoming_manifest:<br/>[{path: 'hello.txt', hash, revision}]"]
    G --> H["Query doc: key_prefix('meta:file:')<br/>→ size metadata"]

    H --> I["Phase: applying-plan"]
    I --> J["Query mirror_state:<br/>mirrored_entries_cursor(share_id)"]
    J --> K{"Compare incoming vs tracked"}

    K --> L["plan_reconciliation()"]
    L --> M["Action: Create{<br/>  path: 'hello.txt',<br/>  content_hash,<br/>  revision<br/>}"]

    M --> N["Fetch blob content:<br/>blobs.get_bytes(hash) → 11 bytes"]
    N --> O["Build FsApplyWork{<br/>  action: Create,<br/>  bytes: Some(11_bytes)<br/>}"]

    O --> P["spawn_blocking: apply_batch()"]
    P --> Q["Create parent dirs if needed"]
    Q --> R["fs::write(root_b/hello.txt, 11_bytes)"]
    R --> S["FsApplyResult{<br/>  path: 'hello.txt',<br/>  kind: Success<br/>}"]

    S --> T["mirror_state.upsert_entry(<br/>share_id, 'hello.txt',<br/>Mirrored, hash, revision)"]

    T --> U["Phase: completed"]

    style F fill:#e1f5fe
    style N fill:#e1f5fe
    style L fill:#fce4ec
    style R fill:#e8f5e9
```

---

## Diagram 8: Data Flow — Which Protocol Carries What

```mermaid
graph LR
    subgraph "Node A (Owner — Write)"
        A_FS["Filesystem<br/>(hello.txt)"]
        A_Watch["Watcher"]
        A_Doc["Iroh Doc<br/>(Write replica)"]
        A_Blob["Iroh Blob Store"]
    end

    subgraph "Wire"
        QUIC["QUIC Transport<br/>(encrypted UDP)"]
    end

    subgraph "Node B (Joiner — Read)"
        B_Doc["Iroh Doc<br/>(Read replica)"]
        B_Blob["Iroh Blob Store"]
        B_Sync["Read-Sync<br/>Loop"]
        B_Recon["Reconciler"]
        B_FS["Filesystem<br/>(hello.txt)"]
    end

    A_FS -->|"inotify/poll"| A_Watch
    A_Watch -->|"doc.set_bytes()"| A_Doc
    A_Doc -->|"hash blob"| A_Blob
    A_Doc -->|"iroh-docs CRDT"| QUIC
    A_Blob -->|"iroh-blobs"| QUIC
    QUIC -->|"iroh-docs CRDT"| B_Doc
    QUIC -->|"iroh-blobs"| B_Blob
    B_Sync -->|"query doc"| B_Doc
    B_Sync -->|"get_bytes(hash)"| B_Blob
    B_Sync -->|"plan"| B_Recon
    B_Recon -->|"apply batch"| B_FS

    style QUIC fill:#fff3e0
    style A_Doc fill:#e1f5fe
    style B_Doc fill:#e1f5fe
```

---

## Diagram 9: Entitlement Claim ALPN Handshake

```mermaid
sequenceDiagram
    participant B as Node B (Joiner)
    participant Net as QUIC Connection
    participant A as Node A (Owner)

    B->>Net: Connect to A's endpoint<br/>(address from invite source_nodes)
    Net->>A: QUIC handshake<br/>(TLS 1.3, Ed25519 identity)

    B->>Net: Open ALPN stream<br/>protocol: "/kinhive/entitlement-claim/1"
    Net->>A: Stream opened

    B->>A: JSON request:<br/>{ticket_str, entitlement_id}

    Note over A: Validation checks:
    A->>A: 1. Ticket + entitlement exist, not revoked/expired
    A->>A: 2. Ticket not claimed by another node
    A->>A: 3. Entitlement belongs to this ticket / bound to B
    A->>A: 4. Ticket policy allows the claim
    A->>A: 5. Entitlement Cedar policy allows the join

    alt All checks pass
        A->>A: Emit EntitlementClaimed + ConsumerBound (if newly bound)
        A->>A: Emit GrantCreated (only if no grant yet)
        A->>A: Emit Whitelisted (if not whitelisted)
        A->>A: auth.allow(B.node_id)
        A-->>B: JSON response: {ok: true, shareId, capability}
    else Any check fails
        A-->>B: JSON response: {ok: false, error: "reason"}
    end
```

---

## Diagram 10: Event-Sourced Persistence

```mermaid
flowchart LR
    subgraph "tickets.sqlite3 (Event-Sourced)"
        EV["events (append-only log)<br/>stream_id, event_type, payload,<br/>metadata, sequence, created_at"]
        SNAP["snapshots<br/>stream_id, state,<br/>last_sequence"]
        TSC["ticket_state_cache<br/>(TicketReducer projection)"]
        PSC["peer_state_cache<br/>(PeerReducer projection)"]
        TRSC["trust_state_cache<br/>(TrustReducer projection)"]
        JT["joined_tickets<br/>(local-only, NOT event-sourced)"]
    end

    subgraph "mirror_state.sqlite3 (Ephemeral Sync State)"
        ME["mirror_entries<br/>share_id, relative_path,<br/>kind, content_hash, revision"]
        SA["space_authors<br/>share_id, author_id"]
        RMC["read_mirror_configs<br/>share_id, root_path"]
    end

    subgraph "Event Streams"
        TS["ticket:ticket-N<br/>Issued → EntitlementCreated<br/>→ EntitlementClaimed → ReIssued"]
        PS["peer:node_id<br/>GrantCreated → GrantRevoked"]
        TRS["trust:granter:grantee<br/>SpaceTrustGranted → SpaceTrustRevoked"]
    end

    TS -->|"emit_strict()"| EV
    PS -->|"emit_strict()"| EV
    TRS -->|"emit_strict()"| EV
    EV -->|"TicketReducer::reduce()"| TSC
    EV -->|"PeerReducer::reduce()"| PSC
    EV -->|"TrustReducer::reduce()"| TRSC
    EV -->|"snapshot at threshold"| SNAP

    style EV fill:#e8f5e9
    style TSC fill:#e8f5e9
    style PSC fill:#e8f5e9
    style TRSC fill:#e8f5e9
    style SNAP fill:#e8f5e9
```

**Event sourcing flow:**

1. Business logic calls `emit_strict(store, events)` — never mutates tables directly
2. Events appended atomically to `events` table
3. Projection caches rebuilt via reducers (pure `(State, Event) → (State, Effects)`)
4. Readers query projection caches, never the event log directly
5. Snapshots taken at configurable threshold for fast replay

---

## Diagram 11: Authorization Enforcement Loop

```mermaid
flowchart TD
    A["enforce_authorization_once()<br/>runs every 10s (configurable)"]
    A --> B["List all issued tickets<br/>(from ticket_state_cache)"]
    B --> C["For each ticket's entitlements:"]
    C --> D{"Status?"}
    D -->|"Expired"| E["Mark for cascade"]
    D -->|"Claimed + has Cedar policy"| F["Re-evaluate Cedar<br/>with currentTimestamp"]
    D -->|"Pending"| G["Skip"]
    F --> H{"Cedar verdict?"}
    H -->|"Allow"| G
    H -->|"Deny"| E

    E --> I["Find peer grants linked<br/>to affected entitlements"]
    I --> J["Emit GrantRevoked + ReadSyncStopped<br/>+ WhitelistRevoked + EntitlementExpired<br/>(+ TicketExpired if all entitlements expired)"]
    J --> K["stop_doc(share_id)"]
    K --> L["auth.revoke(peer_node_id)"]
    L --> M["auth.disconnect_peer(peer_node_id)<br/>→ strict mode only: close QUIC (VarInt 403)"]
    M --> N["Record EntitlementExpired activity"]

    style J fill:#e8f5e9
    style M fill:#fce4ec
```

---

## Timing Profile (Typical)

| Step                           | Duration   | Bottleneck               |
| ------------------------------ | ---------- | ------------------------ |
| Share creation                 | <100ms     | Iroh doc create          |
| Invite creation                | <100ms     | Cedar policy gen         |
| Entitlement claim (ALPN)       | <50ms      | QUIC round-trip          |
| Ticket import + sync start     | 1-5s       | QUIC CRDT handshake      |
| Watcher initial scan           | <100ms     | Empty dir                |
| File write detection (notify)  | <500ms     | Debounce window          |
| File write detection (polling) | 0-10s      | Poll interval (10s base) |
| Iroh CRDT propagation          | <1s        | QUIC background sync     |
| Read-sync loop wake            | 0-3s       | 3s polling interval      |
| Reconciliation + file write    | <100ms     | Small files              |
| Auth enforcement cycle         | 10s        | Configurable interval    |
| **Total (notify path)**        | **~2-10s** |                          |
| **Total (polling path)**       | **~2-20s** |                          |
