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
- **HTTP Control Plane**: Owner-instance UI/API orchestration (share lifecycle + diagnostics), distinct from P2P data transport
- **Content Addressing**: Immutable content identified by hash (Blake3)
- **Documents**: Mutable collaborative spaces for shared directories with CRDT semantics
- **Tickets**: Shareable tokens containing node ID, addresses, and capabilities
- **Author Keys**: Identity/signing keys (Ed25519) for each participant
- **Private Relay Network**: Trusted relay servers run by the friend group
- **Directional Trust**: Per-directory, independent trust relationships
- **Endpoint Whitelist**: In-memory peer allowlist enforced after TLS handshake via `EndpointHooks`

## Capability Model Location

Capability invitation rules and capability-surface evolution are documented in [Part 1: Content Sharing](./01-content-sharing.md) and treated as the single source of truth.

## Transport Roles

- **Control plane (HTTP API)**: Used by the local frontend/server workflow to orchestrate actions such as share creation, ticket generation/join, and node info queries.
- **Data plane (Iroh subprotocols)**: All peer replication/sync communication occurs over Iroh (`iroh-docs`, `iroh-blobs`, `iroh-gossip`) after ticket + whitelist authorization.
- **Deployment note**: HTTP may be exposed through reverse proxies when operators choose to do so; this does not change the data-plane model and should be treated as an administrative surface.

## Relay Expectations

- Relay-assisted reachability is allowed when direct connection is not immediate.
- Relay is a connectivity primitive only: it advertises/reaches node presence and helps establish transport paths.
- Relay should not have visibility into share metadata or content beyond transport-level routing information.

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
- Read-mirror behavior plus local-only extras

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

- TLS 1.3 peer identity verification via Ed25519 raw public keys
- After-handshake endpoint whitelist enforcement via `EndpointHooks`
- Ticket-based peer authorization (nodes extracted from shared ticket)
- No IP allowlist required
- Defense against spoofing and timing attacks
- Minimal metadata leakage on rejection

**Use when**: Understanding how Alice blocks untrusted peers after verifying their Ed25519 identity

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

1. Peer connects via iroh QUIC (Ed25519 node keypair is the TLS certificate)
2. After TLS handshake, Alice's AuthHook checks remote node ID against whitelist
3. If node ID not on whitelist: connection rejected (iroh closes ALPN-level)
4. If valid: connection established, iroh-docs/blobs sync proceeds normally

**Current implementation**: after_handshake whitelist (auth.rs) — unknown peers always rejected; peers admitted exclusively via ticket-join (`shareJoin` extracts node IDs from `DocTicket` and adds them to the whitelist)
**Active direction**: Keep authorization and capabilities ticket-based; persist trusted peers so they survive restarts
```

---

## Next Steps

1. **Review each section** in the separate documents
2. **Understand the separation** - Each pillar is independent
3. **Implementation status**:
   - ✅ **Phase 1 complete**: Endpoint whitelist via `EndpointHooks` (auth.rs) with ticket-based peer discovery
   - 🔲 **Phase 2 planned**: Content sharing with CRDT (Part 1) — design only, not yet implemented
   - 🔲 **Phase 3 planned**: Backup space management (Part 2) — design only, not yet implemented
4. **Test thoroughly**:
   - Test untrusted peer rejection (Part 3)
   - Test asymmetric trust scenarios (Part 1)
   - Test quota enforcement (Part 2)
5. **Monitor & iterate**:
   - Audit connection attempts
   - Verify no metadata leaks
   - Validate CRDT merges

---

# Part 1: Content Sharing (R/O and R/W)

See [01-content-sharing.md](./01-content-sharing.md) for full details.

---

# Part 2: Backup Space Sharing

See [02-backup-space.md](./02-backup-space.md) for full details.

---

# Part 3: Connection Initialization (Metadata Privacy)

See [03-connection-security.md](./03-connection-security.md) for full details.
