# Analysis: Project Assessment, Trusted Peer Multi-Source Sync, and Backup Space Compatibility

## Business Context

### Vision

kinhive-tracker aims to be a **safe, reliable, P2P file sharing platform** that bridges the worlds of torrenting (fast, decentralized, multi-source) and centralized platforms (simple UX, access control, trust). Future goal: provide a shareable, P2P **backup space** for friends where hosts cannot read files.

### Key Requirements

1. **Stealth**: Untrusted entities should ideally not know the app is running
2. **Directional trust**: Alice shares with Bob (read-only or writable via Cedar policies); Bob can re-share to Carol; Carol treats files as Bob's (origin-agnostic)
3. **Offline resilience**: When Alice stops sharing, Bob keeps downloaded files but can't get more
4. **Independent stop/resume**: Both sides can stop/resume syncing independently
5. **Trusted peer multi-source sync**: If Carol gets directory X from both Alice and Bob, and both mark Carol as "trusted peer", Carol should know they're the same directory and sync from both in parallel (speed/load balancing)
6. **Future backup space**: Encrypted storage where host can't read files (pull-only entitlement) — must not be blocked by current design decisions

## Project Fingerprint

- **Backend**: Rust (axum + iroh 0.98.2 + iroh-docs 0.98.0 + iroh-blobs 0.100.0 + iroh-gossip 0.98.0 + rusqlite)
- **Frontend**: Ripple/TSRX + Express proxy
- **Auth model**: Ticket-based (iroh DocTicket) + Entitlement claims (custom ALPN) + Cedar policies
- **Sync**: iroh-docs (CRDT key-value) for metadata + iroh-blobs (BLAKE3 content-addressed) for data
- **Current state**: Bidirectional sync working; Cedar entitlements with constraints; sort-merge reconciler; watcher (polling + OS-native)

---

## Part 1: High-Level Project Assessment

### What's Working Well

| Area            | Status  | Strength                                                                |
| --------------- | ------- | ----------------------------------------------------------------------- |
| **Transport**   | Solid   | iroh TLS + QUIC gives mutual auth, NAT traversal, relay fallback        |
| **Auth model**  | Strong  | Two-layer (transport + Cedar) allows fine-grained, revocable policies   |
| **Sync engine** | Working | Sort-merge reconciler is O(1) memory, handles renames, fault-tolerant   |
| **Stealth**     | Partial | No global discovery; ticket-based = only people you invite can find you |

### What Needs Work

| Area                        | Gap                                                        | Impact                                                   |
| --------------------------- | ---------------------------------------------------------- | -------------------------------------------------------- |
| **Multi-source**            | No concept of "same content from different peers"          | Can't parallelize or load-balance                        |
| **Content addressing**      | iroh-docs keys are path-based, not hash-based at app level | Can't deduplicate across shares                          |
| **Offline handling**        | No explicit "disconnected" state management                | UX unclear when peer goes away                           |
| **Per-request enforcement** | Cedar policies evaluated at join time only                 | Read peers could theoretically access anything post-join |
| **Conflict resolution**     | LWW only; no user-facing conflict UI                       | Silent data loss on concurrent edits                     |

### Architecture Alignment with Vision

The current architecture is **well-suited** for the core vision but needs **three extensions** to reach the full promise:

1. **Content identity layer** (hash-based deduplication) — enables trusted peer multi-source
2. **Entitlement lifecycle management** (revocation propagation, offline handling) — enables safe re-sharing
3. **Encrypted blob storage mode** (client-side encryption) — enables backup space

---

## Part 2: Comparative Analysis — Multi-Source Sync in Existing P2P Systems

### BitTorrent: The Gold Standard for Multi-Source Downloads

**How it works:**

- Content split into **pieces** (128 KiB – 16 MiB), each identified by SHA-256 hash
- Peers download pieces from **any peer in the swarm** that has them
- "Rarest-first" piece selection ensures high availability
- **Same content from different sources is automatically detected** by matching piece hashes
- Peers become seeders for pieces they've received → exponential distribution

**Key insight for kinhive:**

> BitTorrent's multi-source works because content identity is hash-based and global — if you have the same hash, you have the same content, regardless of who gave it to you.

**Applicable patterns:**

- Piece-level content addressing (iroh-blobs already does this via BLAKE3)
- Download from any provider that has the right hash
- iroh-blobs `Downloader` already supports specifying multiple providers

**Not applicable:**

- Open swarm model (we need invitation-only access)
- Optimistic unchoking (we don't need incentive mechanisms for trusted peers)

### Syncthing: Trusted Device Clusters

**How it works:**

- **Device IDs** (SHA-256 of certificate) identify peers globally
- **Folders** shared between explicitly paired devices
- Same folder shared with multiple devices → all devices sync the same content
- **Block-level deduplication**: Files divided into blocks; if a block exists locally (even from a different file), it's reused instead of re-downloaded
- **Untrusted devices**: XChaCha20-Poly1305 encryption where host stores encrypted blobs — can relay but not read

**Relevant concepts:**

- **Folder types**: Send-only, Receive-only, Send & Receive — maps to our Read/Write capabilities
- **Introducer configuration**: Device A can introduce Device B to Device C for a folder → automatic trust propagation (similar to our re-sharing use case)
- **Untrusted encrypted devices**: Exactly the pattern needed for backup space (host stores encrypted data, can't read it, trusted devices decrypt with shared password)

**Key insight for kinhive:**

> Syncthing's "untrusted device" pattern — where the host stores encrypted blobs and only trusting peers can decrypt — is directly applicable to our backup space goal.

### Iroh Ecosystem: What We Already Have

**iroh-blobs capabilities:**

- Content-addressed via **BLAKE3 hash** (32-byte root hash)
- Verified streaming with incremental integrity checks
- **Collections**: ordered sequence of hashes referencing other blobs
- `Downloader` with `download(hash, Some(provider_id))` — already supports specifying a peer
- Blobs are automatically deduplicated by hash in the store

**iroh-docs capabilities:**

- CRDT key-value store with `(namespace, author, key)` entries
- Entry values are BLAKE3 hashes pointing into blob store
- Range-based set reconciliation for efficient sync
- Multi-writer via AuthorId (each peer has unique author)
- Gossip-based live notification of new entries

**Key insight:**

> iroh-blobs already provides content-addressed storage and could serve the same piece from any provider. The missing link is a **content identity layer** that maps "Alice's file X" and "Bob's file X" to the same BLAKE3 hash, enabling the download to be sourced from either.

---

## Part 3: Trusted Peer Multi-Source Sync — Design Proposals

### The Core Problem

Carol receives directory X from Alice (via share A) and the same directory from Bob (via share B). Today these are **completely independent** iroh-docs documents with independent blob stores. Even if Alice and Bob share identical files, Carol downloads them twice.

### Proposal A: Hash-Based Content Deduplication (Recommended)

**Concept:** Leverage iroh-blobs' content-addressing to avoid redundant downloads. If a blob hash already exists in the local store (from any share), skip the download.

```mermaid
flowchart TD
    A[Alice's share: file.txt → hash abc123] -->|Download blob abc123| C[Carol's blob store]
    B[Bob's share: file.txt → hash abc123] -->|Check: abc123 exists?| C
    C -->|Yes, skip download| D[No redundant transfer]
    C -->|No, download from Bob| E[Normal download]
```

**Implementation:**

1. Before downloading a blob in `sync/apply.rs`, check if the BLAKE3 hash already exists in the local blob store
2. If it exists, create a local reference (no network transfer)
3. If not, download from the share's provider as usual

**Pros:**

- Works **today** with minimal changes — iroh-blobs is already content-addressed
- No new protocol needed — this is purely a local optimization
- No trust model changes — each share remains independent
- Files don't need to be "the same share" — any matching hash benefits

**Cons:**

- Doesn't enable **parallel download from multiple peers** for a single blob
- Deduplication only helps when files are identical (no partial/block-level matching)
- Each share still maintains independent metadata

**Effort:** Low (reconciler/apply changes only)

### Proposal B: Multi-Provider Blob Downloads

**Concept:** When downloading a blob, specify multiple peer addresses to iroh-blobs' `Downloader`. Let iroh handle provider selection and failover.

```mermaid
flowchart TD
    subgraph Carol's Node
        R[Reconciler needs blob xyz789]
        D[iroh-blobs Downloader]
    end
    R -->|download hash xyz789 from providers| D
    D -->|Try Alice first| A[Alice's node]
    D -->|Failover to Bob| B[Bob's node]
    D -->|Result| R
```

**Implementation:**

1. Maintain a **content provider registry**: `HashMap<Blake3Hash, Vec<NodeId>>`
2. When any share's metadata references a blob hash, register the share's owner as a provider for that hash
3. In `apply_batch()`, pass all known providers to `Downloader.download(hash, providers)`
4. iroh-blobs handles retry, failover, and connection reuse

**Pros:**

- Enables **failover** — if Alice is offline, download from Bob
- Future: could enable **parallel chunk download** from multiple providers (BitTorrent-style)
- Leverages existing iroh-blobs downloader infrastructure

**Cons:**

- Requires a cross-share content index
- Trust boundary question: should Carol download Alice's content from Bob? (Answer: yes, because the hash verification means Bob can't tamper with it)
- New state to manage (provider registry) — must handle peer disconnection

**Effort:** Medium (new provider registry + reconciler integration)

### Proposal C: Shared Namespace with Trust Attestation (Breaking Change)

**Concept:** Instead of separate iroh-docs per share, use a **single document** for content that is semantically the same directory, with multiple author entries.

**Implementation:**

1. When Carol is invited to "X" by both Alice and Bob, a "namespace linking" mechanism declares that Alice's doc and Bob's doc represent the same content
2. Entries from both authors coexist in one document
3. Conflict resolution uses iroh-docs' built-in CRDT semantics (latest-per-key-per-author)

**Pros:**

- Most semantically correct — truly "same directory, multiple sources"
- iroh-docs handles multi-writer natively

**Cons:**

- **Breaking change** to the share model (one doc per share → shared docs)
- Namespace capability sharing is complex (Alice must grant Bob access to her namespace, or vice versa)
- Requires a new concept of "directory identity" separate from namespace identity
- Privacy concern: merging namespaces may leak metadata between Alice and Bob

**Effort:** High; **not recommended** for near-term

### Recommended Approach: A + B Combined

**Phase 1 (immediate value):** Implement Proposal A — hash-based deduplication. Zero protocol changes, purely local optimization. If Carol downloads `file.txt` from Alice and the same file exists in Bob's share, the second download is free.

**Phase 2 (medium-term):** Implement Proposal B — multi-provider blob downloads. When Carol's reconciler needs a blob, it checks all connected peers that have registered as providers for that hash. This enables failover and (in future) parallel transfer.

**Phase 3 (long-term, optional):** If parallel chunk-level transfer becomes important, investigate iroh-blobs' verified streaming capabilities for multi-provider range requests. This is the closest to BitTorrent's piece-level swarming but requires iroh-blobs API extensions.

### What "Trusted Peer" Means in This Context

The term "trusted peer" in the user's vision maps to:

> **A peer that Carol has independently verified provides content for a known directory, and from whom Carol is willing to accept blob data for that directory's content hashes.**

This does NOT require:

- Alice and Bob to know about each other
- Any shared secret or mutual trust between Alice and Bob
- A centralized directory of content providers

It DOES require:

- Carol to have valid shares from both Alice and Bob
- Both shares to reference files with matching BLAKE3 hashes
- Carol's node to maintain a provider registry keyed by blob hash

### User Experience

```
Carol's UI:
┌─────────────────────────────────────────┐
│ Shared Folder: Venice Trip              │
│ Sources: Alice (online), Bob (online)   │
│                                         │
│ 📁 photos/                              │
│   📄 IMG_001.jpg  ✓ synced (via Alice)  │
│   📄 IMG_002.jpg  ✓ synced (via Bob)    │
│   📄 IMG_003.jpg  ⏳ downloading (Bob)  │
│                      Alice offline      │
│                                         │
│ Status: 2 providers, 97% synced         │
└─────────────────────────────────────────┘
```

---

## Part 4: Future Compatibility — Backup Space Constraints

The backup space feature (spdd/analysis/02-backup-space-design.md) requires:

1. **Client-side encryption**: Blobs encrypted before upload to backup provider
2. **Pull-only entitlement**: Backup host can only serve blobs, not read them
3. **Quota enforcement**: Storage limits negotiated between provider and consumer
4. **Redundancy**: Same content backed up to multiple providers

### Design Constraints to Preserve Now

| Constraint                                          | Why It Matters                                                                                                                 | Current Status                            |
| --------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------ | ----------------------------------------- |
| **Content identity must be hash-based**             | Encrypted blobs have different hashes than plaintext → backup dedup needs either convergent encryption or an indirection layer | ✅ Already BLAKE3-based                   |
| **Provider abstraction must be pluggable**          | Backup providers serve blobs differently (no iroh-docs, just blob storage)                                                     | ⚠️ Currently tightly coupled to iroh-docs |
| **Entitlement model must support "store-only"**     | Backup hosts store but can't decrypt → need new Cedar action "Store" distinct from "Read"                                      | ⚠️ Cedar schema only has "Join" action    |
| **Blob storage must support encrypted mode**        | Blobs stored encrypted-at-rest with client-managed keys                                                                        | ❌ Not implemented                        |
| **Multi-provider registry must handle mixed trust** | Some providers are full-trust (shared content), some are store-only (backup)                                                   | ❌ No provider registry yet               |

### Decisions That Would Block Backup Space

Avoid these:

1. ❌ Assuming all blob providers can read content (backup providers can't)
2. ❌ Coupling sync logic to specific iroh-docs document structure (backup might use raw blobs)
3. ❌ Using namespace ID as the sole content identifier (backup blobs exist outside namespaces)
4. ❌ Hardcoding "download = trust" (backup providers download from you but you don't trust their content)

### Safe Architectural Direction

The recommended Phase 1+2 trusted peer approach (hash-based dedup + multi-provider registry) is **compatible with backup space** because:

- Content identity is hash-based (works for both plaintext and encrypted modes with the right indirection)
- Provider registry is decoupled from iroh-docs (backup providers are just blob sources)
- No assumptions about provider trust level (registry can tag providers as "full" vs "store-only")

---

## Part 5: Stealth Properties Assessment

### Current Stealth Posture

| Attack Surface          | Stealth Level | Details                                                                                                                      |
| ----------------------- | ------------- | ---------------------------------------------------------------------------------------------------------------------------- |
| **Network discovery**   | 🟢 Strong     | No global DHT, no broadcast. Only ticket holders know your endpoint                                                          |
| **Relay visibility**    | 🟡 Moderate   | iroh relay servers see encrypted traffic flow (not content). Operator of default N0 relays could observe connection patterns |
| **Port fingerprinting** | 🟡 Moderate   | QUIC on a consistent port could be fingerprinted by ISPs. iroh uses standard QUIC, not disguised                             |
| **Protocol detection**  | 🟡 Moderate   | ALPN negotiation is visible to middleboxes during TLS handshake. Custom ALPNs ("EntitlementClaim") are distinctive           |
| **DNS leaks**           | 🟢 Strong     | No DNS resolution for peer connections (direct IP or relay)                                                                  |

### Recommendations for Improving Stealth

1. **Self-hosted relays**: Run your own relay to avoid N0's infrastructure seeing traffic patterns
2. **ALPN obfuscation**: Use generic ALPN strings that look like standard HTTPS/H3 traffic
3. **Port randomization**: Use ephemeral ports to avoid consistent fingerprinting
4. **Future**: Consider Tor/I2P transport adapter for iroh-net (high complexity, significant latency cost)

---

## Part 6: Re-Sharing Semantics

### Current Model

Alice → Bob (Read ticket) → Bob has files. Can Bob share with Carol?

**Today:** Bob can generate a new ticket from his own iroh-docs document (if Write capability). For Read-only Bob, he cannot generate tickets from the iroh-docs layer — the namespace capability doesn't allow re-sharing.

### Proposed Model

Bob should be able to re-share files he's received from Alice:

1. **Bob creates a new share** from his synced directory (his local filesystem copy)
2. Bob's share is an **independent document** with Bob as author
3. Carol receives from Bob and treats files as Bob's — she doesn't know about Alice
4. If Alice revokes Bob's access: Bob keeps downloaded files, can continue sharing them from his local copy, but won't get new updates from Alice

This model is **already supported** by the current architecture:

- Bob has files on disk from the read-sync
- Bob can `POST /api/shareCreate` pointing to his synced directory
- Bob becomes the owner/author of a new independent share
- Carol joins Bob's share normally

**No new protocol work needed** — this is a UX/workflow feature.

---

## Summary of Recommendations

| Priority | Item                                         | Effort | Value                                        |
| -------- | -------------------------------------------- | ------ | -------------------------------------------- |
| **P0**   | Hash-based blob deduplication (Proposal A)   | Low    | Eliminates redundant downloads across shares |
| **P1**   | Multi-provider blob registry (Proposal B)    | Medium | Enables failover and future parallelism      |
| **P1**   | Cedar "Store" action for backup entitlements | Low    | Unblocks backup space design                 |
| **P2**   | Provider trust tagging (full vs store-only)  | Low    | Separates sharing from backup                |
| **P2**   | Self-hosted relay documentation              | Low    | Improves stealth                             |
| **P3**   | Parallel chunk-level multi-source download   | High   | BitTorrent-style swarming                    |
| **P3**   | Client-side blob encryption mode             | High   | Enables backup space                         |

---

## Rejected Alternatives

### Alt 1: Use iroh-docs multi-writer for same namespace

Rejected because merging namespaces leaks metadata between independent sharers, violates privacy model, and requires breaking changes to the one-doc-per-share model.

### Alt 2: Build custom swarm protocol on top of iroh-net

Rejected because iroh-blobs' content-addressed download infrastructure already provides the necessary primitives. Building a custom swarming layer would duplicate effort and diverge from the iroh ecosystem.

### Alt 3: Use Syncthing's untrusted device protocol directly

Rejected because we're on the iroh stack, not Syncthing's BEP. However, the **conceptual pattern** (password-based encryption, untrusted relays) is directly applicable and should inform the backup space design.

---

## Related Artifacts

- Current design: `spdd/analysis/01-content-sharing-design.md` (capability model)
- Backup space vision: `spdd/analysis/02-backup-space-design.md` (encrypted storage)
- Security model: `spdd/analysis/03-connection-security-design.md` (trust assumptions)
- Ticket architecture: `spdd/analysis/08-ticket-architecture-design.md` (entitlement flow)
