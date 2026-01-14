# Decentralized P2P Media Sharing Architecture with Iroh

## System Overview

A trust-based, peer-to-peer mesh network for sharing multimedia libraries with selective permissions and distributed backup. **Privacy-first design**: No public DHT, no discoverable metadata, fully private network invisible to untrusted parties.

## Key Concepts


### Three Separate Concerns

This architecture is split into three independent pillars, each documented separately:


1. **[Part 1: Content Sharing](./01-content-sharing.md)** - Who can read and/or write to shared directories
   - Directional, per-directory trust relationships
   - Asymmetric R/O and R/W permissions
   - CRDT-based conflict resolution
   - Content-addressed blobs for deduplication
   - Filename collision handling


2. **[Part 2: Backup Space](./02-backup-space.md)** - Storage allocation and quota management
   - Separate from content sharing
   - Stateless serving by backup provider
   - Quota enforcement and consumer-initiated growth
   - Multi-provider redundancy
   - Independent of read/write permissions

3. **[Part 3: Connection Security](./03-connection-security.md)** - Metadata-private peer initialization
   - Early untrusted peer rejection
   - Cryptographic tickets (not IP allowlists)
   - Four-phase connection handshake
   - Zero metadata leak on authentication failure
   - Dynamic peer addresses supported

## Key Components

- **Iroh Node**: Each user runs an Iroh node for P2P communication (DHT disabled)
- **Content Addressing**: Immutable content identified by hash (Blake3)
- **Documents**: Mutable collaborative spaces for shared directories with CRDT semantics
- **Tickets**: Shareable tokens containing node ID, addresses, and capabilities
- **Author Keys**: Identity/signing keys (Ed25519) for each participant
- **Private Relay Network**: Trusted relay servers run by the friend group
- **Directional Trust**: Per-directory, independent trust relationships

## Architecture Overview

The complete system rests on three independent pillars:

1. **Content Sharing** - Asymmetric, directional trust per directory with CRDT-based merging
2. **Backup Space** - Separate quota and storage allocation management
3. **Connection Security** - Early untrusted peer rejection via cryptographic tickets (no IP allowlists)

Each pillar solves a specific problem without mixing concerns. Together they create a privacy-preserving, trust-based P2P system where:
- **Metadata is never publicly discoverable** - No DHT, no public relays, no cloud infrastructure
- **Peers are authenticated before any state access** - Identity verified before loading documents
- **Storage and sharing decisions are completely independent** - Can back up with Bob while only reading from Carol
- **IP addresses are irrelevant to security** - Dynamic IPs work seamlessly via cryptographic verification
- **No central authority required** - Completely decentralized friend-to-friend network

## Why Three Separate Documents?

Previously, this architecture was documented as a single combined sequence diagram, which led to confusion about how different concepts interact. By separating them:

- **Clearer mental model** - Each concern stands alone
- **Independent implementation** - Build content sharing without worrying about backup quotas
- **Better conflict resolution** - Understand CRDT semantics without backup noise
- **Easier security review** - Focus on connection initialization without other layers
- **Room for extension** - Add new concerns (e.g., collaborative editing rights) without re-architecting

---

## Detailed Documentation

### Part 1: Content Sharing (R/O and R/W)
**File**: [01-content-sharing.md](./01-content-sharing.md)

**Key Topics**:
- Directional trust relationships
- Asymmetric R/O and R/W permissions
- CRDT-based conflict resolution
- Filename collision handling via content addressing
- Per-author entry signing
- Local-only write enforcement

**Use when**: Understanding how Alice and Bob can have different views of "Venice Photos"

### Part 2: Backup Space Sharing
**File**: [02-backup-space.md](./02-backup-space.md)

**Key Topics**:
- Storage contribution separate from content sharing
- Stateless serving by backup provider
- Quota management and enforcement
- Consumer-initiated quota growth
- Multi-provider redundancy patterns
- Independent storage and sharing decisions

**Use when**: Understanding how Bob can back up with Alice while Alice only reads from Carol

### Part 3: Connection Initialization (Metadata Privacy)
**File**: [03-connection-security.md](./03-connection-security.md)

**Key Topics**:
- Four-phase connection handshake
- Early untrusted peer rejection
- Cryptographic ticket verification
- No IP allowlist required
- Defense against spoofing and timing attacks
- Minimal metadata leakage

**Use when**: Understanding how Alice blocks untrusted peers without revealing anything about her network

---

## Quick Reference

### Permission Model
```
Alice's trust configuration (per-directory, per-user):

Venice Photos:
  ├─ Bob: R/O (read-only)
  └─ Carol: R/W (read + write)

Family Vault:
  ├─ Bob: R/W (read + write)
  └─ Carol: None (no access)
```

### Backup Model
```
Storage relationships (independent of permissions):

Bob's backup requests:
  ├─ Alice: 100GB allocation → Bob's "MyVacation"
  └─ Carol: 100GB allocation → Bob's "MyVacation"

Alice's backup offers:
  ├─ Bob: 100GB used
  └─ Carol: 50GB used
```

### Connection Security
```
Untrusted peer attempts connection:

1. Sends ticket (contains peer_node_id + signature)
2. Alice verifies signature cryptographically
3. If invalid: immediate rejection (no metadata leaked)
4. If valid: connection established, now safe to load state
```

---

## Next Steps

1. **Review each section** in the separate documents
2. **Understand the separation** - Each pillar is independent
3. **Implement in phases**:
   - Phase 1: Connection security (Part 3)
   - Phase 2: Content sharing with CRDT (Part 1)
   - Phase 3: Backup space management (Part 2)
4. **Test thoroughly**:
   - Test untrusted peer rejection (Part 3)
   - Test asymmetric trust scenarios (Part 1)
   - Test quota enforcement (Part 2)
5. **Monitor & iterate**:
   - Audit connection attempts
   - Verify no metadata leaks
   - Validate CRDT merges

---

## Summary: Three Pillars

The complete system rests on three independent pillars:

1. **Content Sharing** - Asymmetric, directional trust per directory with CRDT-based merging
2. **Backup Space** - Separate quota and storage allocation management
3. **Connection Security** - Early untrusted peer rejection via cryptographic tickets (no IP allowlists)

Each pillar solves a specific problem without mixing concerns. Together they create a privacy-preserving, trust-based P2P system where:
- Metadata is never publicly discoverable
- Peers are authenticated before any state access
- Storage and sharing decisions are completely independent
- IP addresses are irrelevant to security

---

# Part 1: Content Sharing (R/O and R/W)

See [01-content-sharing.md](./01-content-sharing.md) for full details.

---

# Part 2: Backup Space Sharing

See [02-backup-space.md](./02-backup-space.md) for full details.

---

# Part 3: Connection Initialization (Metadata Privacy)

See [03-connection-security.md](./03-connection-security.md) for full details.

Trust relationships are **per-directory, directional, and independent**:

- **Alice → Bob**: Alice allows Bob to read "Venice Trip"
- **Bob → Alice**: Bob disallows Alice to read his copy of "Venice Trip"
- **Result**: Bob can see Alice's content, but Alice cannot see Bob's additions

This enables scenarios where:
- Alice shares documents with Bob (R/O)
- Bob can contribute (R/W) to his own view
- Alice never sees Bob's private additions
- Carol might be bidirectional with Alice but unidirectional with Bob

## Content Sharing Diagram

```mermaid
sequenceDiagram
    participant A as Alice (Venice2024 Owner)
    participant B as Bob
    participant C as Carol

    Note over A,C: Initial Sharing Setup

    A->>A: Create Document "Venice2024"<br/>(Alice is author)
    A->>A: Import photos<br/>(returns content hashes)
    A->>A: Generate R/O ticket for Bob<br/>(capability: read, no write)
    A->>B: Send ticket (secure out-of-band)

    B->>B: Accept ticket & verify Alice's signature
    B->>A: Connect & request Document state
    A->>B: Sync Document metadata
    B->>A: Request content blobs by hash
    A->>B: Stream verified photo data
    B->>B: Store & pin locally<br/>(Bob now "seeds" content)

    A->>A: Generate R/W ticket for Carol<br/>(capability: read + write)
    A->>C: Send ticket (secure out-of-band)

    C->>C: Accept ticket & verify Alice's signature
    C->>A: Connect & request Document state
    A->>C: Sync Document metadata
    C->>A: Request content blobs
    A->>C: Stream photo data
    C->>C: Store & pin locally

    Note over A,C: Bob & Carol Each Maintain Own View

    Note over B: Bob's Local State (R/O Only)

    B->>B: Import new photo locally<br/>(not shared: "Bob_private_beach.jpg")
    B->>B: Create LOCAL entry in Document<br/>(signed by Bob)
    B->>B: ❌ CANNOT sync to Alice<br/>(R/O means read-only from Alice)
    B->>B: ❌ CANNOT sync to Carol<br/>(no trust relationship with Carol)
    B->>B: Bob's Document now has<br/>Alice's photos + Bob's photos<br/>(locally only)

    Note over C: Carol's Local State (R/W)

    C->>C: Import new photo locally<br/>("Carol_sunset.jpg")
    C->>C: Create entry signed by Carol<br/>(in Document "Venice2024")
    C->>A: Sync Document update<br/>(Carol has write access)
    A->>A: Verify Carol's signature & accept<br/>Carol as contributor
    A->>A: Store Carol's entry<br/>(now in Alice's Document)
    A->>A: Do NOT sync Carol's photo<br/>to Bob (Bob is R/O)
    A->>C: Send all updates<br/>(including other contributors)
    C->>C: Carol's Document now has<br/>Alice's photos + Carol's photos

    Note over A,C: Result: Three Independent Views

    A->>A: Alice's view:<br/>• Alice's photos<br/>• Carol's photos<br/>• NO Bob's additions
    B->>B: Bob's view:<br/>• Alice's photos<br/>• Bob's photos<br/>• NO Carol's content
    C->>C: Carol's view:<br/>• Alice's photos<br/>• Carol's photos<br/>• NO Bob's content
```

## Conflict Resolution: Asymmetric Multi-Contributor Scenario

**Scenario:**
- Alice creates "Venice2024" (R/W to Carol, R/O to Bob)
- Bob secretly adds photos to his local copy
- Carol adds photos and syncs with Alice
- Alice syncs new updates

```
Document State Timeline:

Alice's Version (ground truth):
├── photo_001.jpg (Alice's original)
├── Carol_sunset.jpg (Carol added, synced to Alice)
├── Carol_selfie.jpg (Carol added, synced to Alice)
└── [CRDT metadata]: author=Carol, timestamp=T2, timestamp=T3
`Bob's Version (local only):
├── photo_001.jpg (from Alice)
├── Bob_beach.jpg (Bob added locally, NOT synced)
├── Bob_dinner.jpg (Bob added locally, NOT synced)
└── [CRDT metadata]: author=Bob (not replicated)

Carol's Version (synced with Alice):
├── photo_001.jpg (Alice's original)
├── Carol_sunset.jpg (Carol added)
├── Carol_selfie.jpg (Carol added)
└── [CRDT metadata]: synchronized with Alice
```

**Conflict Resolution Strategy:**

1. **Bob's Additions Don't Conflict** (because they're local-only)
   - Bob has R/O access to Alice's Document
   - Bob's local writes don't propagate
   - No conflict possible
   - Alice never sees "Bob_beach.jpg"

2. **Carol's Additions Integrate Cleanly** (CRDT merge)
   - Both Alice and Carol can write
   - CRDT (Conflict-free Replicated Data Type) handles concurrent edits
   - Merge strategy: Last-Write-Wins (LWW) for same key
   - Tombstones for deletes (mark as deleted, don't remove)
   - No data loss

3. **Bob Later Gets R/W Access** (hypothetical)
   - Old Bob edits remain local (lost if not manually migrated)
   - New Bob edits propagate to Alice & Carol
   - Carol sees Bob's new content immediately
   - Alice can choose to sync with Carol (pulling Bob's content transitively)

## Permission Model: Per-Directory, Per-User

```
┌─────────────────────────────────────────────────────┐
│ Alice's Trust Configuration                         │
├─────────────────────────────────────────────────────┤
│ Directory: Venice2024                               │
│  ├─ Bob:  R/O (read-only)                          │
│  │        → Bob can download & seed                │
│  │        → Bob cannot contribute                  │
│  │                                                  │
│  ├─ Carol: R/W (read + write)                      │
│  │        → Carol can download & seed              │
│  │        → Carol can add/edit content             │
│  │        → Carol's changes sync to Alice          │
│  │        → Alice decides what to sync elsewhere   │
│  │                                                  │
│  └─ Dave:  None (no access)                        │
│           → Dave cannot discover or access         │
│                                                     │
│ Directory: FamilyPhotos                            │
│  ├─ Bob:   R/W                                     │
│  ├─ Carol: None                                    │
│  └─ Dave:  R/O                                     │
│                                                     │
│ Directory: PrivateVault                            │
│  └─ (Nobody else)                                  │
└─────────────────────────────────────────────────────┘
```

---

# Part 2: Backup Space Sharing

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

    C->>C: Store 100GB of Bob's content<br/>(different physical location)

    B->>B: Delete local data<br/>(free up space on personal laptop)
    B->>A: "Is my backup complete?"
````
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
`│  ├─ Read: YES (Alice can serve blobs)              │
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

---

# Part 3: Connection Initialization (Metadata Privacy)

## Goal: Block Untrusted Peers Before Any Information Leak

**Principles:**
1. Verify peer identity BEFORE accepting any data
2. Use content-addressed tickets (not IP allowlists)
3. Disconnect immediately on identity mismatch
4. Minimize timing/size side-channels

## Connection Initialization Sequence
```mermaid
sequenceDiagram
    participant U as Untrusted Peer
    participant A as Alice (Iroh Node)
    participant LS as Alice's Local Secrets<br/>(encrypted at rest)

    Note over U,A: Phase 1: Initial Connection Attempt

    U->>A: UDP packet to Alice's IP<br/>(any Iroh node could send this)
    A->>A: Receive QUIC Initial packet<br/>Check: packet size, source IP<br/>Action: no immediate rejection<br/>(attackers can spoof IPs anyway)

    Note over U,A: Phase 2: Early Handshake (No Metadata Revealed)

    U->>A: QUIC ClientHello<br/>Content: random cookie<br/>NO: Alice's name, content hashes,<br/>NO: friend list, backup quotas<br/>⚠️ Timing analysis possible<br/>(fast/slow response if known)

    A->>A: QUIC ServerHello with token<br/>Content: stateless cookie (TLS 1.3)<br/>Action: do NOT load any per-peer state yet

    Note over U,A: Phase 3: Token Validation<br/>(First Metadata Check Point)

    U->>A: QUIC client sends cookie back<br/>+ClientHello (full)<br/>+Ticket struct (from saved file)

    A->>LS: Load ticket contents<br/>(encrypted storage)<br/>→ Extract: expected_peer_nodeId<br/>→ Extract: document_capability<br/>→ Extract: permission (R/O or R/W)

    A->>A: CRITICAL: Verify peer identity<br/>Algorithm:<br/>1. Extract peer's claimed_node_id<br/>2. Verify: claimed_node_id == expected_node_id<br/>(using cryptographic signature)<br/>3. If mismatch → REJECT immediately<br/>   (do NOT reveal why)

    alt Peer Identity Matches
        Note over A: ✅ Peer is trusted
        U->>A: QUIC connection established<br/>(TLS complete)
        A->>A: Now safe to load:<br/>• Document metadata<br/>• Content hash list<br/>• Peer's current permissions<br/>• Peer's backup quota (if applicable)
    else Peer Identity Does NOT Match
        Note over A: ❌ Peer is untrusted
        A->>U: Send generic error or timeout<br/>(no metadata leaked)
        A->>A: Log attempt<br/>Action: CLOSE connection immediately<br/>Action: do NOT respond to further packets<br/>Reason: early rejection limits side-channels
    end

    Note over U,A: Phase 4: Post-Authentication (Safe Operations)

    U->>A: Request "Venice2024" Document
    A->>A: Verify permission for Venice2024<br/>Check: peer has R/O or R/W<br/>Action: send Document if allowed<br/>Action: reject if not allowed<br/>Action: timeout (not "access denied")<br/>to avoid leaking document existence

    U->>A: Request blob "abc123"
    A->>A: Verify permission + check local storage<br/>Action: stream blob if authorized<br/>Action: return 404 if not authorized<br/>Reason: blob could exist elsewhere
```

## Implementation Details: Early Rejection

**Ticket Structure** (contains identity material):

```rust
struct ShareTicket {
    // Identity verification
    peer_node_id: NodeId,                    // Who they claim to be
    peer_public_key: PublicKey,              // For signature verification

    // Connection info
    relay_addresses: Vec<SocketAddr>,        // Relay servers to try
    direct_addresses: Vec<SocketAddr>,       // Direct IPs (can change)

    // Capability
    document_id: DocumentId,                 // Which doc to access
    permission: Permission,                  // R/O or R/W

    // Metadata (minimal)
    issued_at: Timestamp,
    expires_at: Timestamp,

    // Signature by issuer (Alice)
    issuer_signature: Signature,
}
```

**Connection Handler Pseudocode:**

```python
async fn handle_connection(incoming_quic_conn):
    """
    Accept incoming connection from unknown peer.
    GOAL: Reject untrusted peers before any state is accessed.
    """

    # STEP 1: Complete TLS handshake (generic, no peer identity yet)
    try:
        quic_conn = await tls_handshake(incoming_quic_conn)
    except:
        # TLS failed - reject without reason
        return

    # STEP 2: Read ticket from client's first message
    try:
        ticket_bytes = await quic_conn.read_stream(stream_id=0)
        ticket = deserialize_ticket(ticket_bytes)
    except:
        # Invalid message - close immediately
        quic_conn.close()
        return

    # STEP 3: CRITICAL - Verify peer identity BEFORE accessing any state
    try:
        # Extract claimed peer ID from QUIC connection
        claimed_peer_id = quic_conn.peer_node_id
````

        # Verify signature on ticket
        if not verify_signature(
            message=ticket.document_id + ticket.permission,
            signature=ticket.issuer_signature,
            public_key=ticket.peer_public_key
        ):
            # Signature invalid - untrusted peer
            log_security_event("Invalid signature from", claimed_peer_id)
            quic_conn.close()  # No response
            return

        # Verify peer ID matches ticket
        if claimed_peer_id != ticket.peer_node_id:
            # Identity mismatch - untrusted peer
            log_security_event("Identity mismatch", claimed_peer_id)
            quic_conn.close()  # No response
            return

        # Verify ticket hasn't expired
        if current_time() > ticket.expires_at:
            quic_conn.close()
            return

    except Exception as e:
        # Any error during verification = untrusted
        log_security_event("Verification error", e)
        quic_conn.close()
        return

    # STEP 4: NOW it's safe to load state (peer is verified as trusted)
    try:
        peer_config = load_peer_config(claimed_peer_id)
        document = load_document(ticket.document_id)

        # Verify permission still valid
        if ticket.permission not in peer_config.allowed_permissions:
            quic_conn.close()
            return

        # Handle protocol messages from trusted peer
        await handle_trusted_peer(
            quic_conn,
            document,
            ticket.permission,
            peer_config
        )

    except Exception as e:
        log_error(e)
        quic_conn.close()
```

## Metadata Leak Prevention Checklist

```
During TLS Handshake (Phase 2):
  ✅ DO: Return generic server hello
  ✅ DO: Use stateless cookies (no state loaded)
  ❌ DON'T: Reveal server software/version
  ❌ DON'T: Expose any peer names in certificate
  ❌ DON'T: Include document hints in certificate

During Token Validation (Phase 3):
  ✅ DO: Verify signature cryptographically
  ✅ DO: Close immediately on mismatch
  ✅ DO: Log attempt (not to peer)
  ❌ DON'T: Send "invalid peer" response
  ❌ DON'T: Send timing-based indicators
       (use constant-time operations)
  ❌ DON'T: Respond differently to wrong NodeId vs wrong Signature

After Authentication (Phase 4):
  ✅ DO: Check permission per-request
  ✅ DO: Return generic 404 for unauthorized
  ✅ DO: Timeout instead of "permission denied"
  ❌ DON'T: Confirm document existence if unauthorized
  ❌ DON'T: Confirm peer identity if unauthorized
  ❌ DON'T: Reveal any internal state
```

## Why Not IP Allowlists?

**Problem 1: Dynamic IPs**
- Bob might be at home (IP: 192.168.1.5)
- Bob travels and connects from cafe (IP: 203.0.113.42)
- If allowlist has only home IP, Bob's connection fails
- Bob has to ask Alice to update allowlist → breaks privacy

**Problem 2: Compromised IPs**
- Attacker steals Bob's IP (spoofing)
- Allowlist accepts attacker's connection
- Attacker pretends to be Bob
- Without signature verification, attacker gets access

**Solution: Cryptographic Verification**
- Ticket contains Bob's `peer_node_id` + Bob's `public_key`
- Bob signs his claims with private key
- Only Bob (who has private key) can generate valid signature
- IP address doesn't matter, is irrelevant
- Ticket is proof, not allowlist entry

## Defense in Depth: Early Rejection Example

```
Scenario: Attacker learns Alice's IP and tries to connect

Attacker                              Alice
  |                                     |
  |-------- QUIC Initial ------>        |
  |                            [no action yet]
  |<------- ServerHello--------         |
  |
  |-------- ClientHello + Ticket -->    |
  |                            [Alice verifies signature]
  |                            [Signature invalid!]
  |                            [Alice closes connection]
  |<------- (no response) ------        |
  |                            [Alice logs attempt]
  |
  | [Attacker is rejected]
  | [Alice revealed: nothing]
  | [Attacker learned: connection exists at this IP]
  |
  | Attacker learns nothing about:
  |   - Document names
  |   - Peer list
  |   - Alice's content
  |   - Even that Alice is using Iroh
```

---

## Technical Implementation Summary

### Iroh Configuration

```toml
[iroh]
# Disable public discovery
dht_enabled = false
mdns_enabled = false  # Only local network
public_relay = false

# Enable private infrastructure
private_relay_urls = [
  "iroh://friend1.example.com:8080",
  "iroh://friend2.example.com:8080"
]

# Connection security
require_ticket_for_new_peers = true
ticket_signature_algorithm = "ed25519"
connection_timeout = 5000  # ms, reject slow peers
```

### Application State Management

```rust
struct PeerState {
    node_id: NodeId,
    public_key: PublicKey,
    trust_level: TrustLevel,  // Bidirectional per-document
    documents: HashMap<DocumentId, DocumentAccess>,
    backup_quota: BackupQuota,
    last_seen: Timestamp,
    relay_addresses: Vec<SocketAddr>,
}

struct DocumentAccess {
    permission: Permission,  // R/O or R/W
    local_changes: Vec<Entry>,  // Bob's R/O additions
    synced_state: CRDT,  // Synced with Alice
}

enum TrustLevel {
    Trusted,
    Blocked,
    Investigating,  // Optional: before first connection
}
```

### Privacy Monitoring

```
Connection Attempt Log:
  2025-12-16T14:23:45Z - Untrusted peer attempted connection
    Source: [redacted]
    Claimed: [redacted]
    Signature: INVALID
    Action: REJECTED immediately

  2025-12-16T14:24:01Z - Trusted peer connected
    Peer: Bob
    Document: Venice2024
    Permission: R/O
    Synced: 10 new entries

Connection Duration: [do not log exact timestamps for privacy]
Data Transferred: [log volume only, not content hashes]
```

---

## Comparison to Alternatives

| Feature                    | Iroh           | IPFS       | Syncthing |
|---------------------------|----------------|-----------|-----------|
| Directional trust          | ✅ Per-doc     | ❌        | ❌        |
| Separate backup concept    | ✅             | ❌ (mixed)| ⚠️        |
| Asymmetric R/O + R/W       | ✅             | ❌        | ⚠️        |
| Early auth rejection       | ✅ (Tickets)   | ⚠️ (DHT)  | ⚠️        |
| No IP allowlist required   | ✅ (Crypto)    | ✅        | ❌        |
| Privacy from DHT           | ✅             | ❌        | ✅        |
| Metadata privacy           | ✅             | ⚠️        | ✅        |
| NAT traversal              | ✅ Excellent   | ⚠️        | ✅ Good   |

---

## Next Steps

1. **Content Sharing Layer**
   - Implement Document model with CRDT
   - Per-author entry signing
   - Asymmetric trust enforcement
   - Local-only write enforcement (for R/O peers)

2. **Backup Space Layer**
   - Implement quota tracking
   - Enforce allocation limits
   - Separate backup Document from content Document
   - Stateless blob serving

3. **Connection Security**
   - Implement early rejection handler
   - Ticket verification before state access
   - Constant-time signature validation
   - Minimal response sizes (no metadata)

4. **Testing**
   - Test untrusted peer rejection
   - Verify no metadata leaks in connection logs
   - Test IP address changes (ticket still valid)
   - Test asymmetric trust scenarios
   - Test concurrent writes from multiple R/W peers

5. **Monitoring & Privacy**
   - Audit connection attempt logs
   - Monitor for timing attacks
   - Track bandwidth usage (not hashes)
   - Optional: traffic shaping to avoid size-based identification
    → Alice: 50ms latency, 10 MB/s
    → Bob: 20ms latency, 50 MB/s


3. Carol requests from Bob (better connection)
   → Direct P2P (or via relay if needed)
   → No third party knows about this transfer

4. If Bob becomes slow/offline during transfer:
   → Carol seamlessly switches to Alice

   → Resumes from last verified chunk
   → Still no public network queries
```

### Storage Organization

```
~/.local/share/iroh/
├── blobs/              # Content-addressed storage
│   ├── abc123...       # Photo blob
│   ├── def456...       # Video blob
│   └── ...
├── docs/               # Document metadata
│   ├── Venice2024/
│   │   ├── entries     # File listings
│   │   └── authors     # Write permissions
│   └── BobVacation/
└── keys/               # Identity & signing keys
```

## Implementation Considerations

### Quota Management

- Track used/offered space per friend
- Enforce limits at application layer
- Periodic cleanup of unpinned content
- Priority rules (keep latest, most accessed, etc.)

### Metadata Privacy & Security

**Core Privacy Principles:**
- **Zero metadata leakage**: Untrusted parties cannot detect network existence
- **No public DHT**: All peer discovery through trusted channels only
- **Private relay network**: Relays operated by friend group, not public infrastructure
- **Encrypted everything**: Content, metadata, peer addresses all encrypted

**Implementation:**
- End-to-end encryption via Iroh's QUIC/TLS
- Per-document capability tokens (tickets)
- No central server knows content or metadata
- **Secure out-of-band ticket exchange**:
  - In-person meetings (QR codes, NFC)
  - Encrypted messaging (Signal, Matrix)
  - PGP-encrypted email
  - Never via cleartext or public channels

**Private Relay Network:**
- Each user can optionally run a relay server
- Relays only for trusted friends (optional IP whitelist)
- Relay doesn't see content (E2E encrypted)
- Relay only helps NAT traversal for known peers
- Can use home server, VPS, or friend's relay

### Conflict Resolution

- Documents use CRDTs (Last-Write-Wins for same key)
- Multiple adds are merged automatically
- Deletes replicated (tombstones)
- Application can implement custom reconciliation

### Resilience

- Content available if ANY peer online
- Document state syncs automatically
- Failed transfers retry from best peer
- Offline-first architecture

---

## Summary: Three Pillars

The complete system rests on three independent pillars:

1. **Content Sharing** - Asymmetric, directional trust per directory with CRDT-based merging
2. **Backup Space** - Separate quota and storage allocation management
3. **Connection Security** - Early untrusted peer rejection via cryptographic tickets (no IP allowlists)

Each pillar solves a specific problem without mixing concerns. Together they create a privacy-preserving, trust-based P2P system where:
- Metadata is never publicly discoverable
- Peers are authenticated before any state access
- Storage and sharing decisions are completely independent
- IP addresses are irrelevant to security

## Comparison to Alternatives

| Feature          | Iroh           | IPFS           | Hypercore | Syncthing       |
| ---------------- | -------------- | -------------- | --------- | --------------- |
| Mutable docs     | ✅ Native      | ⚠️ IPNS (slow) | ✅ Native | ✅ Native       |
| P2P mesh         | ✅             | ✅             | ✅        | ✅              |
| NAT traversal    | ✅ Excellent   | ⚠️ Limited     | ✅ Good   | ✅ Good         |
| Selective sync   | ✅             | ⚠️ Complex     | ✅        | ❌              |
| Permission model | ✅ Granular    | ❌ Public      | ⚠️ Basic  | ⚠️ Folder-level |
| Performance      | ✅ Fast (QUIC) | ⚠️ Slower      | ✅ Fast   | ✅ Fast         |
| Rust ecosystem   | ✅             | ❌ Go          | ❌ JS     | ❌ Go           |

## Next Steps

---

## Summary: Three Pillars

The complete system rests on three independent pillars:

1. **Content Sharing** - Asymmetric, directional trust per directory with CRDT-based merging
2. **Backup Space** - Separate quota and storage allocation management
3. **Connection Security** - Early untrusted peer rejection via cryptographic tickets (no IP allowlists)

Each pillar solves a specific problem without mixing concerns. Together they create a privacy-preserving, trust-based P2P system where:
- Metadata is never publicly discoverable
- Peers are authenticated before any state access
- Storage and sharing decisions are completely independent
- IP addresses are irrelevant to security
