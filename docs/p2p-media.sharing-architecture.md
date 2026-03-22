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

1. Peer connects via iroh QUIC (Ed25519 node keypair is the TLS certificate)
2. After TLS handshake, Alice's AuthHook checks remote node ID against whitelist
3. If node ID not on whitelist: connection rejected (iroh closes ALPN-level)
4. If valid: connection established, iroh-docs/blobs sync proceeds normally

Current: after_handshake whitelist (auth.rs, kinhive_STRICT_AUTH=1)
Direction: keep authorization and capabilities ticket-based (`DocTicket` + whitelist updates in `shareJoin`)
```

---

## Next Steps

1. **Review each section** in the separate documents
2. **Understand the separation** - Each pillar is independent
3. **Implementation phases**:
   - ~~Phase 1: Connection security (Part 3)~~ ✅ Done — `EndpointHooks` whitelist live; ticket-based capability flow is the active direction
   - Phase 2: Content sharing with CRDT (Part 1) — design only, not yet implemented
   - Phase 3: Backup space management (Part 2) — design only, not yet implemented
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
