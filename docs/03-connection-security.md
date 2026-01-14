# Part 3: Connection Initialization (Metadata Privacy)

## Goal: Block Untrusted Peers Before Any Information Leak

**Principles:**

1. Verify peer identity BEFORE accepting any data
2. Use cryptographic tickets for authentication
3. Disconnect immediately on identity mismatch
4. Minimize roundtrips and timing side-channels

## Out-of-Band Ticket Exchange (Bootstrap New Peers)

**Problem:** A new peer needs to discover Alice's node ID and establish initial trust. This cannot happen in-band (over the Iroh network) because that would reveal metadata to untrusted parties.

**Solution:** Exchange tickets through a secure out-of-band channel. Alice generates a ticket for Bob and sends it through a channel that ensures identity verification without revealing Alice's network metadata.

### Bootstrap Sequence

```
Alice (wants to share with Bob)           Bob (wants to access Alice's content)
     |                                            |
     |--- 1. Generate ShareTicket ------>        |
     |      • bob_node_id (Alice knows this)      |
     |      • permission: R/O                     |
     |      • document_id: Venice2024             |
     |      • issued_at, expires_at               |
     |      • Sign with Alice's private key       |
     |                                            |
     |--- 2. Encode ticket as QR code ------>     |
     |      (or send via Signal, PGP email)       |
     |      (or print on paper in person)         |
     |                                            |
     |      [Out-of-band delivery]                |
     |                                            |
     |                              Bob decodes   |
     |                              and saves     |
     |                              ticket to:    |
     |                              ~/.iroh/tickets/alice_bob.ticket
     |                                            |
     |<--- 3. Bob knows Alice's relay addrs ---  |
     |      (included in ticket)                  |
     |      + Alice's direct IPs (if available)   |
     |      + Alice's node_id                     |
     |                                            |
     |<--- 4. Bob connects with ticket ----------|
     |      (ClientHello + ticket in 0-RTT)       |
     |      Alice verifies signature              |
     |      Connection established!               |
```

### Ticket Generation

```python
def generate_ticket_for_peer(peer_node_id: NodeId, document_id: DocumentId, 
                             permission: Permission) -> ShareTicket:
    """
    Alice generates a ticket to give to Bob.
    Bob will use this ticket to connect and prove his identity.
    """
    
    ticket = ShareTicket(
        # Bob's identity (Alice must know this already)
        peer_node_id=peer_node_id,
        peer_public_key=load_peer_public_key(peer_node_id),  # From offline contact
        
        # How Bob can reach Alice
        relay_addresses=config.private_relay_urls,  # Alice's trusted relays
        direct_addresses=[],  # Optional: Alice's current IPs
        
        # What Bob can access
        document_id=document_id,
        permission=permission,  # R/O or R/W
        
        # Ticket lifecycle
        issued_at=now(),
        expires_at=now() + timedelta(days=90),
        
        # Alice's signature proves she authorized this access
        issuer_signature=sign(
            message=document_id + permission,
            private_key=alice_private_key
        )
    )
    
    return ticket
```

### Out-of-Band Exchange Methods

| Method | Security | Convenience | Best For |
|--------|----------|-------------|----------|
| **QR Code (in person)** | ✅ High (visual) | ✅ Easy | New friend, photo sharing |
| **Signal/WhatsApp** | ✅ High (E2E encrypted) | ✅ Easy | Existing contact |
| **PGP Email** | ✅ High (signed) | ⚠️ Complex | Key infrastructure users |
| **Print on paper** | ✅ Very High | ⚠️ Low | Paranoid setup, offline-first |
| **Phone call (read aloud)** | ✅ Medium (voice verification) | ⚠️ Tedious | Emergency access |

**Why each method works:**
- QR codes: Visual verification prevents MITM
- Signal/WhatsApp: Already encrypted end-to-end by Signal
- PGP: Signature chain proves Alice authorized it
- Paper: Completely offline, no network vulnerability
- Voice: Human verification of key fingerprint

### Bootstrap Example: Alice shares Venice photos with Bob

**Setup phase (happens once, out-of-band):**

1. Alice and Bob meet in person or have existing secure relationship
2. They verify each other's node IDs (e.g., from PGP keys, business cards)
3. Alice:
   ```python
   ticket = generate_ticket_for_peer(
       peer_node_id=bob_node_id,
       document_id="venice_2024",
       permission=Permission::ReadOnly
   )
   
   qr_code = encode_qr(serialize(ticket))
   # Alice shows QR code in person or via encrypted chat
   ```
4. Bob scans QR code → saves ticket to `~/.iroh/tickets/`

**Connection phase (happens automatically after bootstrap):**

1. Bob's Iroh client starts and sees the saved ticket
2. Bob connects to Alice via relay addresses in ticket
3. Bob sends ClientHello + ticket in 0-RTT
4. Alice verifies signature in constant-time
5. If valid → connection established
6. Bob can now read Venice2024 photos

### Discovery of Alice's Node ID

**How does Bob know Alice's node_id initially?**

Alice's node_id is NOT secret - it's her cryptographic identity. Bob can learn it through:

| Source | Example | Trust Model |
|--------|---------|------------|
| **Direct exchange** | Alice texts: "my iroh id is abc123..." | Personal relationship |
| **Existing trust** | Alice's PGP fingerprint known; node_id signed by same key | Key infrastructure |
| **Signal/WhatsApp** | Alice shares in chat (E2E transport) | Platform's E2E security |
| **QR code in person** | Alice shows QR at meetup with venue proof | Social verification |
| **Business card** | Alice's node_id printed + her signature | Formal relationship |

**Why this doesn't leak metadata:**
- Alice's node_id is cryptographic public key, not a secret
- Knowing it doesn't reveal Alice's location, IP, or content
- It's like knowing someone's PGP fingerprint or Signal ID

### Preventing MITM During Bootstrap

**Threat:** Attacker intercepts Alice's QR code and gives Bob a fake ticket with attacker's node_id

**Defense:**
- Bob verifies the signature on the ticket: only Alice (with Alice's private key) can create valid signatures
- Attacker cannot forge Alice's signature without her private key
- If attacker tries to modify the ticket → signature fails
- If attacker creates a new ticket with attacker_node_id → Bob would get access to attacker's content, not Alice's (not useful)

**Example attack failure:**
```
Attacker intercepts QR                Bob's verification
     |                                        |
     | Modifies document_id: Venice2024       |
     | → Hacker2024 (document Bob doesn't    |
     |   have permission for)                |
     |                                        |
     | Re-encodes QR                         |
     |                                        |
     |---> Give QR to Bob             Bob decodes
     |                               Verifies signature
     |                               ❌ FAILS (message changed)
     |                               Rejects ticket
```

## Connection Initialization Sequence

### Optimized 2-Phase Handshake

```mermaid
sequenceDiagram
    participant P as Peer
    participant A as Alice (Iroh Node)
    participant LS as Alice's Local Secrets<br/>(encrypted at rest)

    Note over P,A: Phase 1: QUIC TLS Handshake + Ticket Delivery (0-RTT Capable)

    P->>A: QUIC ClientHello<br/>+ Ticket struct (in 0-RTT data or early data)<br/>Content: peer_node_id, signed capability
    A->>LS: Lookup & extract ticket metadata<br/>→ Expected peer NodeId<br/>→ Document capability<br/>→ Permission (R/O or R/W)

    A->>A: CRITICAL: Verify peer identity<br/>Algorithm (constant-time):<br/>1. Extract claimed_node_id from QUIC<br/>2. Verify signature on ticket<br/>3. If invalid → close (no response)

    alt Peer Identity Verified
        Note over A: ✅ Peer is trusted
        A->>P: ServerHello (TLS complete)
        A->>A: Now safe to load & serve:<br/>• Document metadata<br/>• Content hashes<br/>• Peer's permissions<br/>• Backup quota (if applicable)
    else Peer Identity Invalid
        Note over A: ❌ Peer is untrusted
        A->>A: Log attempt (no response sent)<br/>Action: CLOSE connection<br/>Action: Release resources
    end

    Note over P,A: Phase 2: Authenticated Operations (Optional Roundtrips)

    P->>A: Request "Venice2024" Document
    A->>A: Verify permission<br/>Action: stream if authorized<br/>Action: timeout if not
    A->>P: Document stream

    P->>A: Request blob "abc123"
    A->>P: Blob stream
```

## Implementation Details: Early Rejection

### Ticket Structure (contains identity material)

```rust
struct ShareTicket {
    // Identity verification
    peer_node_id: NodeId,                    // Who they claim to be
    peer_public_key: PublicKey,              // For signature verification

    // Connection info
    relay_addresses: Vec<SocketAddr>,        // Relay servers to try
    direct_addresses: Vec<SocketAddr>,       // Direct IPs (can change, not validated)

    // Capability
    document_id: DocumentId,                 // Which doc to access
    permission: Permission,                  // R/O or R/W

    // Metadata (minimal)
    issued_at: Timestamp,
    expires_at: Timestamp,

    // Signature by issuer (Alice) over (document_id + permission)
    issuer_signature: Signature,
}
```

### Connection Handler Pseudocode

```python
async fn handle_connection_0rtt(incoming_quic_conn):
    """
    Accept incoming connection with 0-RTT ticket delivery.
    GOAL: Verify peer identity in ONE roundtrip before any state access.

    Timeline:
      T=0: Peer sends ClientHello + ticket in 0-RTT data
      T=1: Alice verifies signature (constant-time, ~1ms)
      T=2: If valid, ServerHello sent; peer can start requesting data
    """

    # Extract ticket from 0-RTT data (delivered with ClientHello)
    try:
        ticket_bytes = await quic_conn.get_0rtt_data()
        ticket = deserialize_ticket(ticket_bytes)
    except:
        # Invalid message format - close immediately
        quic_conn.close()
        return

    # CRITICAL: Verify peer identity BEFORE completing TLS or loading any state
    try:
        # Extract peer node ID from QUIC handshake
        claimed_peer_id = quic_conn.peer_node_id

        # Verify signature (constant-time operation ~1ms)
        message_to_verify = ticket.document_id + ticket.permission
        if not constant_time_verify(
            message=message_to_verify,
            signature=ticket.issuer_signature,
            public_key=ticket.peer_public_key
        ):
            # Signature invalid - close without response
            log_security_event("Invalid signature from", claimed_peer_id)
            quic_conn.close()
            return

        # Verify peer node ID matches ticket (prevents ID spoofing)
        if claimed_peer_id != ticket.peer_node_id:
            log_security_event("Identity mismatch from", claimed_peer_id)
            quic_conn.close()
            return

        # Verify ticket hasn't expired
        if current_time() > ticket.expires_at:
            quic_conn.close()
            return

    except Exception as e:
        # Any error = untrusted
        log_security_event("Verification error", e)
        quic_conn.close()
        return

    # NOW it's safe to complete TLS and load state
    try:
        # Complete TLS handshake
        await quic_conn.complete_handshake()

        # Load peer state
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

### Roundtrip Optimization

**Original 4-phase approach:**
- Round 1: ClientHello → ServerHello
- Round 2: ClientHello (resume) + stateless token → ClientFinished
- Round 3: Ticket validation → start operations
- **Total: 3 roundtrips**

**Optimized 2-phase approach (with 0-RTT):**
- Round 1: ClientHello + ticket (0-RTT) → ServerHello + accept/reject
- Round 2: First authenticated operation
- **Total: 1 roundtrip for authentication**

**Key optimization: 0-RTT ticket in ClientHello**
- Peer sends ticket immediately in QUIC 0-RTT data
- Alice verifies signature before completing TLS
- Reject decision made before ServerHello completes
- Eliminates token exchange roundtrip entirely

## Defense in Depth: Early Rejection Example

```
Scenario: Attacker learns Alice's IP and attempts connection

Attacker                              Alice
  |                                     |
  |---- QUIC ClientHello ------>        |
  |     + Ticket (0-RTT)                |
  |                            [Verify signature]
  |                            [Signature invalid!]
  |                            [Close connection]
  |
  | [Attacker is rejected]
  | [Alice revealed: nothing]
  | [Attacker learned: nothing about Alice's network]
  |
  | Attacker learned nothing about:
  |   - Document names
  |   - Peer list
  |   - Alice's content
  |   - Even that Alice is using Iroh
```

## Metadata Leak Prevention

```
During 0-RTT Ticket Delivery (Phase 1):
  ✅ DO: Verify signature before processing anything
  ✅ DO: Use constant-time operations for signature check
  ✅ DO: Close connection silently on verification failure
  ❌ DON'T: Send "invalid ticket" response
  ❌ DON'T: Respond differently for signature vs expiry failures
  ❌ DON'T: Load any state before signature is verified

After Authentication (Phase 2):
  ✅ DO: Check permission per-request
  ✅ DO: Return generic timeout for unauthorized
  ✅ DO: Log attempts locally (not to peer)
  ❌ DON'T: Confirm document existence if unauthorized
  ❌ DON'T: Confirm peer identity if unauthorized
  ❌ DON'T: Reveal any internal state
```

### Application State Management

```rust
struct PeerConnectionState {
    // Peer identity (verified during handshake)
    node_id: NodeId,
    public_key: PublicKey,

    // Active connection
    connection_id: String,
    connected_at: Timestamp,
    last_activity: Timestamp,

    // Authorized documents
    trusted_documents: HashMap<DocumentId, Permission>,

    // Backup allocations
    backup_quota: Option<BackupQuota>,

    // Connection stats
    bytes_received: u64,
    bytes_sent: u64,
    messages_received: u64,
    messages_sent: u64,
}
```

### Privacy Monitoring

```
Connection Attempt Log:
  2025-12-16T14:23:45Z - Untrusted peer attempted connection
    Signature: INVALID
    Action: REJECTED immediately

  2025-12-16T14:24:01Z - Trusted peer connected
    Peer: Bob
    Document: Venice2024
    Permission: R/O
    Synced: 10 new entries

Guidelines:
  - Do not log peer IP addresses
  - Do not log exact connection timestamps
  - Log volume of data transferred, not content hashes
```

## Key Properties

- **Cryptographic identity verification** - Peer verified via signature on ticket
- **Early authentication** - Before TLS completion or state loading
- **No metadata leakage** - Connection rejected silently on verification failure
- **Constant-time verification** - Resistant to timing attacks
- **IP-independent** - Dynamic addresses, relay support, NAT traversal all work
- **One roundtrip authentication** - 0-RTT ticket in ClientHello
- **Private relay network** - Only trusted friends run relays

## Iroh Configuration

```toml
[iroh]
# Disable public discovery - prevents metadata leaks to untrusted parties
dht_enabled = false
mdns_enabled = false  # Only local network discovery if needed

# Enable private infrastructure only
private_relay_urls = [
  "iroh://friend1.example.com:8080",
  "iroh://friend2.example.com:8080"
]

# Connection security
require_ticket_for_new_peers = true
ticket_signature_algorithm = "ed25519"

# Aggressive timeouts prevent attackers from holding connections open
connection_timeout = 5000  # ms
handshake_timeout = 2000   # ms, fast peer rejection for slow/invalid clients
```
                             ----- | --- | ----------------                | ❌ Breaks            | ✅ Works