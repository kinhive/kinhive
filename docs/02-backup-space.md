# Part 2: Backup Space Sharing

> **Status: Design document — not yet implemented.** The features described here (backup quotas, storage allocation enforcement, backup-specific tickets, stateless blob serving) have no current backend implementation.

## Concept: Storage Contribution

Separate from content sharing. Focus on:

- **Who offers storage** (backup capacity)
- **Who uses storage** (backup consumer)
- **Quotas and enforcement**
- **Content served by backup provider** (but not authored by them)

## Backup Space Diagram

```mermaid
sequenceDiagram
    participant A as Alice (Storage Provider)
    participant B as Bob (Storage Consumer)
    participant C as Carol (Storage Provider)

    Note over A,B: Backup Setup

    B->>B: Create Document "MyVacation"<br/>(Bob is owner/author)
    B->>B: Import vacation photos<br/>(100GB of content)
    B->>B: Generate backup-specific ticket<br/>(includes: storage allocation request,<br/>no R/W permissions)
    B->>A: Send backup ticket<br/>(out-of-band)

    A->>A: Accept backup ticket from Bob<br/>Verify: quota_requested=100GB<br/>Verify: Bob's node identity<br/>Configure: dedicate 100GB space<br/>Set policy: cannot modify content<br/>Set policy: only Bob can request more

    A->>B: Acknowledge backup agreement<br/>(Alice will store up to 100GB)

    B->>A: Connect via ticket
    B->>A: "Sync all my content to your backup"
    A->>B: Request all content hashes<br/>(from Bob's Document)
    B->>A: Provide content manifest
    A->>B: Request first batch of blobs
    B->>A: Stream blob data
    A->>A: Verify hash & store<br/>Track: 15GB used, 85GB available
    A->>B: Request next batch
    B->>A: Stream more blobs
    A->>A: Track: 50GB used, 50GB available
    B->>A: [Continue until complete]
    A->>A: Track: 100GB used, 0GB available

    Note over A,B: Bob's Backup Stored with Alice

    Note over B: Scenario: Bob Adds More Content<br/>(exceeds quota)

    B->>B: Create new photo<br/>("Bob_new_photo.jpg")
    B->>B: Add to "MyVacation" Document
    B->>A: Try to sync backup<br/>Request: upload new blob
    A->>B: Check quota: 100GB used, 0GB available
    A->>B: ❌ REJECT (quota exceeded)<br/>Error message includes available space

    B->>B: Delete old video locally
    B->>A: Request quota increase<br/>(wants 150GB total)
    A->>A: Decision: check available disk<br/>Check trust level with Bob<br/>Decide: yes, increase to 120GB
    A->>B: Accept quota increase<br/>(now 120GB)

    B->>A: Retry sync
    A->>B: Accept new blob<br/>Track: 100GB used, 20GB available

    Note over A,C: Parallel: Carol Offers Storage

    C->>C: Run Iroh relay & backup server<br/>Advertise: 500GB available
    C->>A: Send backup-provider ticket<br/>(I can backup for you)
    A->>C: Accept offer<br/>(might use later)

    Note over A,B,C: Resilience: Multiple Backups

    B->>B: "I want redundancy"
    B->>C: Send backup ticket<br/>(request 100GB with Carol too)
    C->>B: Accept
    B->>C: Start syncing content
    B->>A: Continue syncing with Alice

    Note over A,B,C: Alice and Carol's Backup Storage

    A->>A: Store 100GB of Bob's content
    C->>C: Store 100GB of Bob's content<br/>(different physical location)

    B->>B: Delete local data<br/>(free up space on personal laptop)
    B->>A: "Is my backup complete?"
    A->>B: ✅ All 100GB present & verified
    B->>C: "Is my backup complete?"
    C->>B: ✅ All 100GB present & verified

    B->>B: Now only keeps:<br/>• Iroh node running<br/>• Minimal local metadata<br/>• All content recoverable from Alice or Carol
```

## Backup Model: Stateless Serving

```
Important: Backup Provider is STATELESS Server

┌─────────────────────────────────────────────────────┐
│ Alice's Backup Storage for Bob                      │
├─────────────────────────────────────────────────────┤
│                                                      │
│ Allocated Space: 100GB                              │
│ Used Space: 100GB                                   │
│ Available Space: 0GB                                │
│                                                      │
│ Quotas:                                             │
│  ├─ Modify: NO (Alice cannot edit)                 │
│  ├─ Delete: NO (Alice cannot delete)               │
│  ├─ Read: YES (Alice can serve blobs)              │
│  ├─ Query: YES (Alice can report status)           │
│  └─ Grow: NO (only Bob can request more)           │
│                                                      │
│ Content:                                             │
│  ├─ hash_abc123: 2GB photo album                   │
│  ├─ hash_def456: 50GB video backup                 │
│  ├─ hash_ghi789: 48GB other media                  │
│  └─ ...                                             │
│                                                      │
│ Alice's role: Storage servant, not owner           │
│ Bob's role: Content owner, quota manager           │
└─────────────────────────────────────────────────────┘
```

## Separation of Concerns

```
Content Sharing (Part 1):
  ├─ Direction: Alice → Bob (trust about content access)
  ├─ Focus: Who sees what content
  ├─ State: Document with per-author entries (CRDT)
  ├─ Metadata: Directory names, file lists, authors
  └─ Permissions: R/O, R/W (read and/or write)

Backup Space (Part 2):
  ├─ Direction: Bob → Alice (request + Alice response)
  ├─ Focus: Storage allocation & enforcement
  ├─ State: Quota tracker, disk space manager
  ├─ Metadata: Used GB, Available GB, Quota limit
  └─ Permissions: Can increase quota request (Bob only)
```

## Implementation Considerations

### Quota Management

- Track used/offered space per friend
- Enforce limits at application layer
- Periodic cleanup of unpinned content
- Priority rules (keep latest, most accessed, etc.)

### Backup Ticket Structure

```rust
struct BackupTicket {
    // Identity (same as ShareTicket)
    peer_node_id: NodeId,
    peer_public_key: PublicKey,

    // Connection info
    relay_addresses: Vec<SocketAddr>,
    direct_addresses: Vec<SocketAddr>,

    // Backup-specific capability
    document_id: DocumentId,           // Which doc to back up
    quota_bytes: u64,                  // Allocation request
    ticket_type: "backup_consumer" | "backup_provider",

    // Validity
    issued_at: Timestamp,
    expires_at: Timestamp,

    // Signature
    issuer_signature: Signature,
}
```

### Backup Provider State

```rust
struct BackupAllocation {
    consumer_id: NodeId,               // Who is backing up
    provider_id: NodeId,               // Who is storing

    document_id: DocumentId,           // What is being backed up
    allocated_bytes: u64,              // Total quota
    used_bytes: u64,                   // Currently used

    content_manifest: Vec<BlobHash>,   // What we're storing
    last_synced: Timestamp,

    // Enforcement
    max_quota: u64,                    // Cannot exceed
    modification_allowed: bool,        // Always false
}
```

### Key Properties

- **Stateless serving** - Provider doesn't own the content, just stores it
- **Quota enforcement** - Hard limits at application layer, not just soft
- **Consumer-initiated growth** - Only consumer can request quota increase
- **Immutable provider role** - Provider cannot modify/delete content
- **Independent of content sharing** - Bob can back up with Alice even if Alice
  doesn't read from Bob
- **Multi-provider redundancy** - Bob can have same content backed up at Alice
  and Carol

## Storage Organization

```
~/.local/share/iroh/
├── blobs/                          # Content-addressed storage
│   ├── abc123...                   # Photo blob
│   ├── def456...                   # Video blob
│   └── ...
├── docs/                           # Document metadata
│   ├── Venice2024/
│   │   ├── entries                 # File listings
│   │   └── authors                 # Write permissions
│   └── BobVacation/
├── backups/                        # Backup tracking
│   ├── backups_provided/           # Space I'm offering
│   │   └── alice_node_id/
│   │       ├── quota: 100GB
│   │       ├── used: 100GB
│   │       └── manifest.json
│   └── backups_received/           # Space I'm using
│       └── alice_node_id/
│           ├── quota: 100GB
│           ├── used: 100GB
│           └── manifest.json
└── keys/                           # Identity & signing keys
```

## Resilience Pattern

### Scenario: Multi-Provider Backup

1. **Bob has content** worth 100GB
2. **Alice backs up Bob** at 100GB quota
3. **Carol backs up Bob** at 100GB quota
4. **Bob deletes local** (keeps node running)
5. **Bob's data recoverable** from Alice or Carol

If Alice goes offline:

- Bob can still access from Carol
- Carol continues to seed

If both go offline:

- Bob's data is safe but inaccessible
- Once either comes back online, Bob can recover

### Scenario: Quota Enforcement

1. **Bob requests** 100GB with Alice
2. **Alice allocates** 100GB backup space
3. **Bob uploads** 100GB of content
4. **Bob tries to add** 10GB more
5. **Alice rejects** (quota exceeded)
6. **Bob requests** to increase to 120GB
7. **Alice evaluates**:
   - Available disk space
   - Trust level with Bob
   - Other allocations
8. **Alice accepts** and increases to 120GB
9. **Bob retries** and succeeds

This separation of concerns means:

- Content sharing decisions don't affect backup quotas
- Backup quotas don't affect read/write permissions
- A peer can be R/O on one document and consuming backup space independently
