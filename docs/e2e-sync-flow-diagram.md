# E2E Sync Flow: `write_joiner_file_syncs_to_owner`

> Full operational trace of bidirectional sync between two peers (Node A = owner, Node B = joiner with Write access).

## Overview

This document traces **every step** the application performs when Node B joins Node A's share with write access, creates a file, and that file syncs back to Node A. It covers HTTP handlers, QUIC transport, Iroh CRDT sync, filesystem watchers, reconciliation, and the entitlement-claim ALPN protocol.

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

    Note over Test,B_FS: Phase 2 — Issue Ticket
    Test->>A_HTTP: POST /api/shareTicket {docId, mode: Write}
    A_HTTP->>A_Iroh: doc.share(Write) → DocTicket
    A_HTTP-->>Test: {ticket, entitlements[]}

    Note over Test,B_FS: Phase 3 — Cross-Whitelist (test-only)
    Test->>A_Iroh: auth.allow(B.node_id)
    Test->>B_Iroh: auth.allow(A.node_id)

    Note over Test,B_FS: Phase 4 — Join Share on Node B
    Test->>B_HTTP: POST /api/shareJoin {ticket, entitlementId, rootPath}
    B_HTTP->>A_Iroh: QUIC/ALPN "entitlement-claim:0"
    A_Iroh-->>B_HTTP: {ok: true}
    B_HTTP->>B_Iroh: docs.import(ticket) → Doc
    B_Iroh->>A_Iroh: doc.start_sync(nodes) [QUIC CRDT]
    B_HTTP->>B_Iroh: docs.author_create() → per-space AuthorId
    B_HTTP->>B_FS: start watcher + read-sync

    Note over Test,B_FS: Phase 5 — Node B Writes File
    Test->>B_FS: fs::write("from-b.txt", "hello from node B")
    B_FS->>B_Iroh: doc.set_bytes(author, "file:from-b.txt", bytes)
    B_Iroh->>A_Iroh: QUIC CRDT sync (background)

    Note over Test,B_FS: Phase 6 — Node A Read-Sync Pulls
    A_Iroh-->>A_FS: read-sync loop wakes (6s interval)
    A_FS->>A_Iroh: Query doc for "file:*" entries
    A_FS->>A_Iroh: blobs.get_bytes(hash)
    A_FS->>A_FS: fs::write(root_a/"from-b.txt", bytes)

    Note over Test,B_FS: Phase 7 — Verification
    Test->>A_FS: poll: root_a/"from-b.txt".exists()?
    A_FS-->>Test: file content == "hello from node B" ✓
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
    L -->|Yes| M[OS-native debounced watcher<br/>500ms debounce, max 50 events]
    L -->|No| N[Polling fallback<br/>2s base → 30s max adaptive]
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

## Diagram 3: Ticket Issuance (Phase 2) — Internal Detail

```mermaid
flowchart TD
    A["POST /api/shareTicket {docId, mode}"] --> B[share_ticket handler]
    B --> C[issue_ticket service]
    C --> D["doc.share(ShareMode::Write,<br/>AddrInfoOptions::RelayAndAddresses)"]
    D --> E["DocTicket{namespace_id, nodes[], capability}"]
    C --> F["Generate Cedar policy<br/>(ticket_id, share_id, constraints)"]
    C --> G["Create StoredEntitlement<br/>(UUID, status:Pending, max_uses:1)"]
    C --> H["ticket_store.insert_ticket()"]
    C --> I["ticket_store.insert_entitlements()"]
    C --> J{"Dual-write: emit events"}
    J --> K["TicketEvent::Issued"]
    J --> L["TicketEvent::EntitlementCreated"]
    C --> M["activity.record(TicketIssued)"]
    C --> N["Return TicketResponse{ticket, entitlements[]}"]

    style D fill:#fff3e0
    style F fill:#fce4ec
    style K fill:#e8f5e9
    style L fill:#e8f5e9
```

**Ticket wire format:** Base32-encoded Iroh DocTicket containing:

- Doc NamespaceId (32 bytes)
- ShareMode (Read or Write)
- Node addresses (direct IP + relay addresses)
- Cryptographic capability seal

---

## Diagram 4: Join Pipeline (Phase 4) — Full 8-Step Pipeline

```mermaid
flowchart TD
    A["POST /api/shareJoin<br/>{ticket, entitlementId, rootPath}"] --> B[share_join handler]

    B --> S1["Step 1: validate_local_ticket()<br/>Check if ticket is in B's own store"]
    S1 -->|"Not found (foreign ticket)"| S2

    S2["Step 2: Parse DocTicket<br/>Decode base32 → nodes[], capability"]
    S2 --> S3

    S3["Step 3: claim_remote_entitlement()"]
    S3 --> S3a["Connect to A via QUIC"]
    S3a --> S3b["Open ALPN 'entitlement-claim:0'"]
    S3b --> S3c["Send {ticket_str, entitlement_id}"]
    S3c --> S3d{"A validates:<br/>entitlement exists?<br/>status == Pending?<br/>Cedar policy allows?"}
    S3d -->|OK| S3e["A responds {ok: true}"]
    S3d -->|Fail| S3f["A responds {ok: false, error}"]

    S3e --> S4["Step 4: import_and_start_sync()"]
    S4 --> S4a["auth.allow(A.node_id)"]
    S4a --> S4b["trusted_peers.remember_many([A.id])"]
    S4b --> S4c["docs.import(ticket)<br/>timeout: 30s"]
    S4c --> S4d["doc.start_sync(ticket.nodes)<br/>→ QUIC CRDT handshake with A"]
    S4c --> S4e["Returns Doc handle"]

    S4e --> S5["Step 5: record_peer_grants()"]
    S5 --> S5a["Upsert peer_grants table"]
    S5 --> S5b["Emit PeerEvent::GrantCreated"]

    S5b --> S6["Step 6: setup_root_path()"]
    S6 --> S6a{"capability == Write?"}
    S6a -->|Write| S6b["author_create() → per-space AuthorId"]
    S6b --> S6c["upsert_space_author()"]
    S6c --> S6d["start_bidirectional_sync()"]
    S6d --> S6e["Start watcher + read-sync"]
    S6a -->|Read| S6f["upsert_read_mirror_root()"]
    S6f --> S6g["start_read_sync_background()"]

    S6e --> S7["Step 7: consume_local_ticket()"]
    S7 --> S7a["(skipped — foreign ticket)"]

    S7a --> S8["Step 8: finalize_join()"]
    S8 --> S8a["ticket_store.claim_entitlement(ent_id, B.id)"]
    S8a --> S8b["Emit TicketEvent::EntitlementClaimed"]
    S8b --> S8c["Insert joined_tickets row"]
    S8c --> S8d["activity.record(ShareJoined)"]
    S8d --> S8e["Return Share{id, capability:Write, root_path}"]

    style S3 fill:#fff3e0
    style S3b fill:#fff3e0
    style S4c fill:#e1f5fe
    style S4d fill:#e1f5fe
    style S5b fill:#e8f5e9
    style S6b fill:#e1f5fe
    style S8b fill:#e8f5e9
```

---

## Diagram 5: File Write → Iroh Doc Ingestion (Phase 5)

```mermaid
flowchart TD
    A["fs::write(root_b/from-b.txt, 17 bytes)"]
    A --> B{"Detection method"}

    B -->|"notify (preferred)"| C["OS inotify/FSEvents<br/>500ms debounce"]
    B -->|"polling (fallback)"| D["Next poll tick (2s)<br/>dir mtime changed → re-read children<br/>stat() → new file detected"]

    C --> E[Watcher event loop receives batch]
    D --> E

    E --> F["ingest_file(from-b.txt)"]
    F --> G["Read file bytes (17 bytes, non-empty)"]
    G --> H{"Empty file?"}
    H -->|"size == 0"| I["Sentinel: write 0x00 byte"]
    H -->|"size > 0"| J["Use raw bytes"]

    J --> K["Resolve per-space AuthorId<br/>mirror_state.get_space_author(share_id)"]
    K --> L["doc.set_bytes(author, 'file:from-b.txt', bytes)<br/>→ Iroh hashes content, stores blob"]
    L --> M["doc.set_bytes(author, 'meta:file:from-b.txt',<br/>{size: 17, mtimeMs: timestamp})"]
    M --> N["Get content hash from doc entry"]
    N --> O["mirror_state.upsert_entry(<br/>share_id, 'from-b.txt',<br/>PathKind::Mirrored, hash, revision)"]
    O --> P["Update in-memory file_states cache"]

    style K fill:#e1f5fe
    style L fill:#e1f5fe
    style M fill:#e1f5fe
```

---

## Diagram 6: QUIC CRDT Sync — Iroh Protocol (Between Phases 5 and 6)

```mermaid
sequenceDiagram
    participant B_Doc as Node B<br/>(Iroh Doc Replica)
    participant QUIC as QUIC Transport<br/>(iroh-net)
    participant A_Doc as Node A<br/>(Iroh Doc Replica)

    Note over B_Doc,A_Doc: After B writes "file:from-b.txt" to its local doc replica

    B_Doc->>QUIC: Namespace sync message<br/>(new entries since last sync)
    QUIC->>A_Doc: Deliver via QUIC stream

    Note over A_Doc: A's doc replica now has<br/>"file:from-b.txt" entry<br/>(hash pointer to blob)

    A_Doc->>QUIC: Request blob by hash<br/>(iroh-blobs protocol)
    QUIC->>B_Doc: Blob request
    B_Doc-->>QUIC: Blob data (17 bytes)
    QUIC-->>A_Doc: Deliver blob

    Note over A_Doc: A now has both the<br/>doc entry AND the blob data<br/>in its local store
```

**Protocol stack:**

| Layer     | Protocol         | Purpose                                         |
| --------- | ---------------- | ----------------------------------------------- |
| Transport | QUIC (UDP)       | Reliable, multiplexed, encrypted connections    |
| Identity  | iroh-net         | Node IDs (Ed25519 public keys), relay discovery |
| Documents | iroh-docs (CRDT) | Replicate key-value namespace entries           |
| Blobs     | iroh-blobs       | Content-addressed blob transfer (hash → bytes)  |
| Auth      | Custom ALPN      | Entitlement-claim handshake before join         |

---

## Diagram 7: Read-Sync Loop — A Pulls B's Changes (Phase 6)

```mermaid
flowchart TD
    A["Read-sync background task wakes<br/>(every ~6 seconds)"]
    A --> B["sync_read_mirror_once()"]

    B --> C["Phase: discovering-local-state"]
    C --> D["Walk root_a directory<br/>→ find pre-existing files<br/>→ mark as LocalExtra"]

    D --> E["Phase: fetching-manifest"]
    E --> F["Query doc: key_prefix('file:')<br/>→ single_latest_per_key()"]
    F --> G["Build incoming_manifest:<br/>[{path: 'from-b.txt', hash, revision}]"]
    G --> H["Query doc: key_prefix('meta:file:')<br/>→ size metadata"]

    H --> I["Phase: applying-plan"]
    I --> J["Query mirror_state:<br/>mirrored_entries_cursor(share_id)"]
    J --> K{"Compare incoming vs tracked"}

    K --> L["plan_reconciliation()"]
    L --> M["Action: Create{<br/>  path: 'from-b.txt',<br/>  content_hash,<br/>  revision<br/>}"]

    M --> N["Fetch blob content:<br/>blobs.get_bytes(hash) → 17 bytes"]
    N --> O["Build FsApplyWork{<br/>  action: Create,<br/>  bytes: Some(17_bytes)<br/>}"]

    O --> P["spawn_blocking: apply_batch()"]
    P --> Q["Create parent dirs if needed"]
    Q --> R["fs::write(root_a/from-b.txt, 17_bytes)"]
    R --> S["FsApplyResult{<br/>  path: 'from-b.txt',<br/>  kind: Success<br/>}"]

    S --> T["mirror_state.upsert_entry(<br/>share_id, 'from-b.txt',<br/>Mirrored, hash, revision)"]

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
    subgraph "Node B (Joiner)"
        B_FS["Filesystem<br/>(from-b.txt)"]
        B_Watch["Watcher"]
        B_Doc["Iroh Doc<br/>(CRDT replica)"]
        B_Blob["Iroh Blob Store"]
    end

    subgraph "Wire"
        QUIC["QUIC Transport<br/>(encrypted UDP)"]
    end

    subgraph "Node A (Owner)"
        A_Doc["Iroh Doc<br/>(CRDT replica)"]
        A_Blob["Iroh Blob Store"]
        A_Sync["Read-Sync<br/>Loop"]
        A_Recon["Reconciler"]
        A_FS["Filesystem<br/>(from-b.txt)"]
    end

    B_FS -->|"inotify/poll"| B_Watch
    B_Watch -->|"doc.set_bytes()"| B_Doc
    B_Doc -->|"hash blob"| B_Blob
    B_Doc -->|"iroh-docs CRDT"| QUIC
    B_Blob -->|"iroh-blobs"| QUIC
    QUIC -->|"iroh-docs CRDT"| A_Doc
    QUIC -->|"iroh-blobs"| A_Blob
    A_Sync -->|"query doc"| A_Doc
    A_Sync -->|"get_bytes(hash)"| A_Blob
    A_Sync -->|"plan"| A_Recon
    A_Recon -->|"apply batch"| A_FS

    style QUIC fill:#fff3e0
    style B_Doc fill:#e1f5fe
    style A_Doc fill:#e1f5fe
```

---

## Diagram 9: Entitlement Claim ALPN Handshake (Phase 4, Step 3)

```mermaid
sequenceDiagram
    participant B as Node B (Joiner)
    participant Net as QUIC Connection
    participant A as Node A (Owner)

    B->>Net: Connect to A's endpoint<br/>(address from ticket)
    Net->>A: QUIC handshake<br/>(TLS 1.3, Ed25519 identity)

    B->>Net: Open ALPN stream<br/>protocol: "entitlement-claim:0"
    Net->>A: Stream opened

    B->>A: JSON request:<br/>{ticket_str, entitlement_id}

    Note over A: Validation checks:
    A->>A: 1. Entitlement exists in DB?
    A->>A: 2. Status == Pending?
    A->>A: 3. Belongs to this ticket?
    A->>A: 4. Cedar policy allows B's node_id?

    alt All checks pass
        A->>A: Mark entitlement grantee_node_id = B.id
        A-->>B: JSON response: {ok: true}
    else Any check fails
        A-->>B: JSON response: {ok: false, error: "reason"}
    end
```

---

## Diagram 10: SQLite Persistence — What Gets Written Where

```mermaid
flowchart LR
    subgraph "tickets.sqlite3"
        IT["issued_tickets<br/>id, share_id, mode, status,<br/>use_count, ticket, cedar_policy"]
        ENT["entitlements<br/>id, ticket_id, grantee_node_id,<br/>status, use_count, max_uses"]
        ITC["issued_ticket_consumers<br/>ticket_id, consumer_peer_id"]
        PG["peer_grants<br/>node_id, share_id, capability"]
        JT["joined_tickets<br/>id, share_id, ticket, root_path"]
        EV["events (append-only)<br/>stream_id, event_type, payload,<br/>sequence, created_at"]
        SNAP["snapshots<br/>stream_id, state_json,<br/>last_sequence"]
    end

    subgraph "mirror_state.sqlite3"
        ME["mirror_entries<br/>share_id, relative_path,<br/>kind, content_hash, revision"]
        SA["space_authors<br/>share_id, author_id"]
        RMC["read_mirror_configs<br/>share_id, root_path"]
    end

    subgraph "Operations → Tables"
        OP1["create_share"] --> SA
        OP2["issue_ticket"] --> IT & ENT & EV
        OP3["share_join"] --> PG & JT & ITC & ENT & EV
        OP4["watcher ingest"] --> ME
        OP5["read-sync apply"] --> ME
        OP6["revoke_ticket"] --> IT & ENT & PG & EV
        OP7["revoke_peer"] --> PG & EV
    end

    style EV fill:#e8f5e9
    style SNAP fill:#e8f5e9
```

---

## Timing Profile (Typical)

| Step                           | Duration   | Bottleneck           |
| ------------------------------ | ---------- | -------------------- |
| Share creation                 | <100ms     | Iroh doc create      |
| Ticket issuance                | <100ms     | Cedar policy gen     |
| Entitlement claim (ALPN)       | <50ms      | QUIC round-trip      |
| Ticket import + sync start     | 1-5s       | QUIC CRDT handshake  |
| Watcher initial scan           | <100ms     | Empty dir            |
| File write detection (notify)  | <500ms     | Debounce window      |
| File write detection (polling) | 1-2s       | Poll interval        |
| Iroh CRDT propagation          | <1s        | QUIC background sync |
| Read-sync loop wake            | 0-6s       | 6s polling interval  |
| Reconciliation + file write    | <100ms     | 17 bytes trivial     |
| **Total (notify path)**        | **~3-7s**  |                      |
| **Total (polling path)**       | **~5-10s** |                      |
