# Analysis V2: Package Identity, Mutable Multi-Source Sync, Auth Stack, and Repository Structure

## Status

- Extends: `GGQPA-XXX-202605031500-[Analysis]-project-assessment-and-trusted-peer-design.md`
- Date: 2026-05-03
- Trigger: Deeper exploration of mutable package concept, continuous auth, and repo structure

---

## Part 1: Do We Need a DHT?

**Short answer: No.** A DHT solves **open-network discovery** — finding peers you don't already know about. kinhive-tracker's model is **invitation-only**: you only connect to peers who gave you a ticket. This eliminates the need for global discovery entirely.

What you _do_ need is a **local content provider registry** — a mapping from `BLAKE3 hash → Vec<NodeId>` that tracks which of your _already-connected_ peers can serve a given blob. This is closer to BitTorrent's _tracker_ concept (a known set of peers for specific content) than to a DHT (a distributed lookup table across strangers).

| Concept                   | BitTorrent           | kinhive-tracker                             |
| ------------------------- | -------------------- | ------------------------------------------ |
| **Discovery**             | DHT / tracker (open) | Ticket exchange (closed, invitation-only)  |
| **Content identity**      | SHA-256 piece hashes | BLAKE3 blob hashes (already in iroh-blobs) |
| **Provider tracking**     | Tracker announces    | Local provider registry (new — to build)   |
| **Multi-source download** | Swarm / rarest-first | iroh-blobs Downloader with provider list   |

**What to build instead of a DHT:** A `ContentProviderRegistry` — a local in-memory map maintained per-node:

```rust
struct ContentProviderRegistry {
    /// blob hash → set of peers known to have it
    providers: HashMap<Blake3Hash, BTreeSet<NodeId>>,
    /// reverse: peer → set of hashes (for cleanup on disconnect)
    peer_index: HashMap<NodeId, HashSet<Blake3Hash>>,
}
```

Populated by: scanning iroh-docs entries from each share → extracting content hashes → registering the share owner's NodeId as a provider for each hash.

---

## Part 2: The Package Concept — A Mutable, Identifiable Content Unit

### Naming

The BitTorrent analogy is "torrent" — an immutable content bundle. We need a term for a **mutable** content bundle with access control. Candidates:

| Name           | Pros                                          | Cons                                                 |
| -------------- | --------------------------------------------- | ---------------------------------------------------- |
| **Package**    | Familiar (npm, cargo), implies bundling       | Implies immutability (versioned releases)            |
| **Vault**      | Implies security/access control, unique       | Implies encryption (conflicts with read-only shares) |
| **Space**      | Broad, extensible, no immutability assumption | Too generic, confusable with disk space              |
| **Channel**    | Implies ongoing updates, mutable by nature    | Implies linear stream, not tree structure            |
| **Collection** | Already used in iroh-blobs for hash sequences | Confusing overlap with existing iroh concept         |
| **Archive**    | Familiar for file bundles                     | Implies finality/immutability                        |
| **Capsule**    | Unique, implies contained + protected         | Unfamiliar, no existing mental model                 |

**Recommendation: "Space"** — it's the term already used in the backup space concept (`spdd/analysis/02-backup-space-design.md`), suggests an area that can grow/change, and maps naturally to "Alice's Space", "shared Space", "backup Space". It's deliberately broad enough to cover both sharing and backup use cases without implying immutability.

Alternative strong contender: **"Vault"** — if the project leans harder into the security/privacy narrative.

### What a Space Is

A Space is a **named, mutable, access-controlled content graph** consisting of:

1. **Identity**: A stable, cryptographic identifier (derived from the iroh-docs `NamespaceId`)
2. **Manifest**: A mutable set of entries (`file:{path}` → BLAKE3 hash) in an iroh-docs document
3. **Content**: The actual blobs referenced by manifest entries (stored in iroh-blobs)
4. **Entitlements**: Cedar policies governing who can read, write, and re-share
5. **Author chain**: The set of AuthorIds that have contributed entries (cryptographically signed)

```mermaid
graph TD
    subgraph "Space X (NamespaceId = 0xABC...)"
        M[Manifest<br/>iroh-docs CRDT] --> |"file:photos/a.jpg"| B1[Blob abc123<br/>BLAKE3 hash]
        M --> |"file:photos/b.jpg"| B2[Blob def456]
        M --> |"meta:name"| N["'Venice Trip'"]
        M --> |"meta:file:photos/a.jpg"| S1["{size: 4200, mtime: ...}"]
    end

    A1[AuthorId α — Alice] -.->|signed entries| M
    A2[AuthorId β — Bob] -.->|signed entries| M

    E1[Entitlement E1 — Alice→Bob Write] --> M
    E2[Entitlement E2 — Alice→Carol Read] --> M
```

### Why iroh-docs NamespaceId IS the Package Identity

The critical insight is that **iroh-docs already provides exactly the mutable-torrent abstraction**:

| Torrent property                   | iroh-docs equivalent             | How it works                                                                      |
| ---------------------------------- | -------------------------------- | --------------------------------------------------------------------------------- |
| **Immutable identity** (info-hash) | **NamespaceId**                  | Derived from the namespace keypair; never changes regardless of content mutations |
| **Piece hashes**                   | **BLAKE3 entry hashes**          | Each `file:` entry's value is a blob hash — content-addressed, verifiable         |
| **Swarm**                          | **Set of peers with capability** | Only peers holding Read or Write capability key can participate                   |
| **Seeder**                         | **Any peer with blob data**      | Any peer that has downloaded a blob can serve it to others                        |

The key difference from BitTorrent: the manifest (list of files + hashes) is **mutable** via the CRDT. Alice can add files, Bob (with Write capability) can edit files, and the NamespaceId stays the same throughout. This is exactly what we need.

### Mutability + Identity: How It Works

When Alice creates a Space:

1. `docs.create()` → generates a unique `NamespaceId` (from Ed25519 keypair)
2. Alice writes entries: `file:a.txt → hash1`, `file:b.txt → hash2`
3. Alice shares with Bob (Write ticket) → Bob gets the Write capability key
4. Bob writes: `file:c.txt → hash3` — signed by Bob's AuthorId
5. The NamespaceId **has not changed** — the Space is still the same Space
6. Carol, with Read capability, sees all three files and can verify each entry's signature

**The NamespaceId is the invariant identity. The manifest entries are the mutable content. BLAKE3 hashes are the verification mechanism.**

### The Alice/Bob/Carol/Derek Scenario — Worked Through

```mermaid
sequenceDiagram
    participant A as Alice (creator)
    participant B as Bob (r/w)
    participant C as Carol (read from both)
    participant D as Derek (attacker)

    A->>A: Create Space X (NamespaceId = 0xABC)
    A->>B: Share X with Write ticket (includes Write capability key)
    A->>C: Share X with Read ticket (includes Read capability key)
    B->>C: Share X with Read ticket (same NamespaceId 0xABC)

    Note over C: Carol now has TWO paths to the same Space X<br/>Both tickets reference NamespaceId 0xABC

    Note over A: Alice goes offline

    B->>B: Add file: "file:new.txt → hash789"<br/>(signed by AuthorId β)
    B->>C: iroh-docs sync delivers Bob's new entry
    C->>C: Verify: entry signed by AuthorId β ✅<br/>Entry is in namespace 0xABC ✅<br/>Bob has Write capability ✅<br/>Apply: download blob hash789 from Bob

    Note over D: Derek tries to inject malicious content

    D->>C: Claims to share Space X

    alt Derek doesn't have the NamespaceId
        C->>C: Derek's ticket has different NamespaceId<br/>Carol knows it's a different Space entirely ✅
    else Derek somehow knows NamespaceId but not Write key
        D->>D: Creates entry "file:virus.exe → hashEvil"
        D->>C: Tries to push entry via iroh-docs
        C->>C: iroh-docs rejects: Derek has no valid<br/>capability key for namespace 0xABC ✅
    else Derek has Read-only key (e.g., leaked ticket)
        D->>D: Creates entry with Read key
        D->>C: Tries to push entry
        C->>C: iroh-docs rejects: Read capability<br/>cannot create entries ✅
    end
```

**Derek's attack fails at the cryptographic layer:**

- Without the NamespaceId: his content is in a different Space — Carol will never confuse them
- With NamespaceId but no Write key: iroh-docs rejects his entries — the capability is cryptographic, not just authorization
- With Read-only key: iroh-docs rejects writes from Read-capability holders

**This is the crucial security property:** the Write capability key is a cryptographic secret shared only with authorized writers. It's not just a policy check — it's embedded in the entry signatures. Derek cannot forge entries without the key, period.

### Privacy: What Elaine Knows (and Doesn't)

If Alice shares Space X with Elaine (Read-only):

**Elaine CAN see:**

- All entries in the manifest (files, metadata)
- Each entry's AuthorId (a random Ed25519 public key)
- That entries come from multiple AuthorIds (e.g., α and β)
- The BLAKE3 hashes of all content

**Elaine CANNOT see:**

- Which AuthorId belongs to which person (AuthorId ≠ NodeId)
- That "AuthorId β" is Bob specifically
- How many peers have Write access
- The entitlement structure (stored only on the owner's node)

**Remaining leakage:** Elaine can infer "this Space has at least 2 contributors" from seeing entries signed by different AuthorIds. If this is unacceptable, a mitigation is for all writers to use a **shared AuthorId** (same signing key), but this sacrifices per-author attribution for privacy. This is a policy decision, not a technical limitation.

### Multi-Source Download for Carol

When Carol has received Space X from both Alice and Bob:

1. **Carol's iroh-docs has a single document** for NamespaceId 0xABC (iroh-docs merges replicas automatically via CRDT)
2. Carol's `ContentProviderRegistry` knows:
   - Alice can serve blobs she authored
   - Bob can serve blobs he authored + blobs he downloaded from Alice
3. When Carol needs blob `hash789`:
   - Check local blob store → if present, done (dedup from Proposal A)
   - If not present, `Downloader.download(hash789, [alice_node_id, bob_node_id])` → iroh-blobs tries both providers
4. If Alice is offline, Bob serves the blob. If both are online, iroh-blobs picks the fastest path.

**This requires no DHT. Carol already knows both providers from her tickets.**

### The Immutability Question: How to Handle Conflicting Mutations

BitTorrent torrents are immutable — once published, the info-hash never changes. Spaces are mutable. What happens when Alice and Bob both edit the same file simultaneously?

**Current behavior (LWW):** iroh-docs uses last-writer-wins by timestamp. If Alice writes `file:doc.txt → hashA` at T=1 and Bob writes `file:doc.txt → hashB` at T=2, Bob's version wins everywhere. Alice's version is silently lost.

**Better behavior (future):** Detect the conflict and surface it:

```
Space X manifest:
  file:doc.txt:
    AuthorId α (Alice): hashA @ T=1
    AuthorId β (Bob):   hashB @ T=2
    → CONFLICT: two authors modified same key
    → Surface to user: "doc.txt has conflicting edits from 2 contributors"
```

iroh-docs actually stores **all author entries** for a key (not just the latest). The `single_latest_per_key` query is a _view_ that picks the winner. We could query `all_per_key` instead and detect conflicts where multiple authors have entries for the same key with different hashes. This is a reconciler enhancement, not a protocol change.

---

## Part 3: Continuous Authorization — Full Stack Requirement

A detailed user story has been created at: `requirements/[User-story-6]continuous-authorization-enforcement.md`

### Authorization Gap Summary

The audit identified 7 gaps across 4 layers:

```mermaid
graph LR
    subgraph "Current: Auth at Join Only"
        J[Join Time] -->|Cedar eval ✅| S[Sync Loop]
        S -->|No auth ❌| B[Blob Serving]
        B -->|No share ACL ❌| D[Disk Apply]
    end

    subgraph "Target: Continuous Auth"
        J2[Join Time] -->|Cedar eval ✅| S2[Sync Loop]
        S2 -->|Per-cycle re-eval ✅| B2[Blob Serving]
        B2 -->|Share-scoped ACL ✅| D2[Disk Apply]
        R[Revocation Event] -->|Immediate disconnect ✅| S2
    end
```

| Layer            | Current               | Gap                                  | Phase |
| ---------------- | --------------------- | ------------------------------------ | ----- |
| **Connection**   | Whitelist check once  | No re-check, no disconnect on revoke | P1    |
| **Sync cycle**   | No auth               | Cedar policy not re-evaluated        | P2    |
| **Blob serving** | No share context      | Any peer gets any blob               | P3    |
| **HTTP API**     | No auth               | All endpoints open                   | P4    |
| **Entry writes** | iroh-docs crypto only | No app-layer author validation       | P5    |

**Critical path:** Phase 1 (revocation takes effect) should ship before any public deployment. Phase 2 (periodic re-validation) completes the policy lifecycle. Phases 3-5 are defense-in-depth hardening.

---

## Part 4: Repository Structure Assessment and Recommendations

### Current Structure (Backend)

```
packages/backend/src/
├── lib.rs                    (620 lines — routing + app factory + startup)
├── api_types.rs              (360 lines — 15+ request/response types)
├── mirror_state.rs           (900 lines — 3 SQLite tables + cursor)
├── reconciler.rs             (800 lines — sort-merge engine)
├── auth.rs                   (200 lines — AuthHook whitelist)
├── ticket_store.rs           (600 lines — issued/joined tickets SQLite)
├── ticket_policy.rs          (300 lines — Cedar policy engine)
├── entitlement_store.rs      (250 lines — entitlement CRUD on ticket_store)
├── entitlement_claim.rs      (200 lines — ALPN protocol handler)
├── peer_grant_store.rs       (150 lines — grant tracking)
├── peer_api.rs               (400 lines — peer HTTP handlers)
├── trusted_peers.rs          (150 lines — JSON-backed peer persistence)
├── activity.rs               (90 lines — event log)
├── error.rs                  (80 lines — error types)
├── handlers/
│   ├── shares.rs             (1000 lines — LARGEST: create/join/sync/list)
│   ├── join_pipeline.rs      (400 lines — multi-step join orchestration)
│   ├── tickets.rs            (150 lines — ticket CRUD)
│   ├── entitlements.rs       (100 lines — entitlement CRUD)
│   └── meta.rs               (300 lines — node info, mounts, OpenAPI)
├── sync/
│   ├── progress.rs           (350 lines — ReadSyncManager lifecycle)
│   └── apply.rs              (400 lines — filesystem mutations)
├── fs/
│   ├── watcher.rs            (500 lines — WatcherManager)
│   ├── notify_adapter.rs     (200 lines — OS-native watcher)
│   ├── validation.rs         (250 lines — path validation)
│   └── watcher_config.rs     (100 lines — ignore patterns)
└── sql/migrations/           (schema SQL files)
```

**Total: ~7,500 lines across 20 files**

### Problems with Current Structure

#### 1. `handlers/shares.rs` is a god module (1000 lines)

It contains: share creation, ticket issuance, share joining, sync orchestration, sync progress queries, share listing, share removal, metadata reading helpers, and the `start_read_sync_background` function. This violates the single-responsibility principle and makes it hard to reason about where a particular behavior lives.

#### 2. Business logic lives in handlers

The `services/` directory exists in the instructions but has no actual service modules yet. Business logic (sync orchestration, reconciliation triggering, manifest fetching) is embedded in HTTP handler functions. This couples sync logic to HTTP request/response, making it impossible to invoke from non-HTTP contexts (e.g., background tasks, ALPN protocol handlers).

#### 3. No concept of "Space" at the module level

The codebase treats shares as database records + iroh-docs documents. There's no domain object representing the Space concept — its state is scattered across `ticket_store`, `mirror_state`, `peer_grant_store`, `watcher`, and `sync/progress`.

#### 4. Auth is fragmented

Authorization logic lives in 5 different files: `auth.rs` (whitelist), `ticket_policy.rs` (Cedar engine), `entitlement_store.rs` (claims), `entitlement_claim.rs` (ALPN), `peer_grant_store.rs` (grants). There's no unified auth service that answers "can peer X do action Y on space Z?"

#### 5. Provider tracking doesn't exist

For multi-source sync, we need to track which peers can serve which content hashes. There's no module for this — the concept of "content provider" doesn't exist in the codebase.

### Recommended Structure

```
packages/backend/src/
├── lib.rs                        (SLIM: routing + app factory only)
├── error.rs                      (unchanged)
├── api_types.rs                  (unchanged — HTTP wire types)
│
├── domain/                       # NEW: Core domain concepts
│   ├── mod.rs
│   ├── space.rs                  # Space aggregate: identity, manifest, capabilities
│   ├── entitlement.rs            # Entitlement lifecycle (claim, expire, revoke)
│   └── content.rs                # Content identity (hash, providers, dedup)
│
├── services/                     # NEW: Business logic (handler-agnostic)
│   ├── mod.rs
│   ├── space_service.rs          # Create/remove/list spaces, orchestrate sync
│   ├── ticket_service.rs         # Issue/revoke/validate tickets
│   ├── sync_service.rs           # Sync orchestration (extracted from shares.rs)
│   ├── auth_service.rs           # Unified: "can peer X do Y on space Z?"
│   └── provider_registry.rs      # Content provider tracking (hash → peers)
│
├── auth/                         # REFACTORED: All auth in one place
│   ├── mod.rs
│   ├── hook.rs                   # AuthHook (iroh endpoint integration)
│   ├── policy.rs                 # Cedar policy engine (from ticket_policy.rs)
│   ├── grants.rs                 # Grant store (from peer_grant_store.rs)
│   └── lifecycle.rs              # NEW: Continuous re-validation, revocation events
│
├── handlers/                     # SLIMMED: Thin HTTP layer
│   ├── shares.rs                 # Delegates to space_service + sync_service
│   ├── join_pipeline.rs          # Delegates to ticket_service + auth_service
│   ├── tickets.rs                # Delegates to ticket_service
│   ├── entitlements.rs           # Delegates to ticket_service
│   ├── peers.rs                  # (renamed from peer_api.rs)
│   └── meta.rs                   # Unchanged
│
├── store/                        # CONSOLIDATED: All persistence
│   ├── mod.rs
│   ├── ticket_store.rs           # SQLite tickets + entitlements
│   ├── mirror_state.rs           # SQLite mirror entries + conflicts
│   ├── trusted_peers.rs          # JSON-backed peer persistence
│   └── activity.rs               # Event log
│
├── sync/                         # UNCHANGED but sync logic extracted to services
│   ├── progress.rs               # ReadSyncManager lifecycle
│   └── apply.rs                  # Filesystem mutations
│
├── fs/                           # UNCHANGED
│   ├── watcher.rs
│   ├── notify_adapter.rs
│   ├── validation.rs
│   └── watcher_config.rs
│
├── protocol/                     # NEW: Non-HTTP protocol handlers
│   ├── mod.rs
│   ├── entitlement_claim.rs      # ALPN handler (moved from root)
│   └── blob_auth.rs              # NEW: Blob serving authorization wrapper
│
├── reconciler.rs                 # UNCHANGED (pure algorithm)
└── sql/migrations/               # UNCHANGED
```

### Key Changes Explained

| Change                        | Why                                                                                                   | Effort |
| ----------------------------- | ----------------------------------------------------------------------------------------------------- | ------ |
| **Add `domain/`**             | Core concepts (Space, Entitlement, Content) get proper types instead of being scattered across stores | Medium |
| **Add `services/`**           | Extract business logic from handlers; enables reuse from background tasks and protocol handlers       | Medium |
| **Consolidate `auth/`**       | Single place for all authorization decisions; enables the continuous auth requirement                 | Medium |
| **Add `protocol/`**           | Non-HTTP protocol handlers (ALPN, blob auth) get their own home                                       | Low    |
| **Move stores to `store/`**   | Persistence layer is clearly separated from business logic                                            | Low    |
| **Slim `lib.rs`**             | App factory + routing only; no business logic leaks                                                   | Low    |
| **Slim `handlers/shares.rs`** | From 1000 lines to ~200; sync orchestration moves to `sync_service`                                   | Medium |

### Migration Strategy

This restructure should happen **incrementally**, not as a big-bang refactor:

1. **Phase A:** Create `services/` with `auth_service.rs` — needed for continuous auth requirement anyway
2. **Phase B:** Extract sync orchestration from `shares.rs` → `services/sync_service.rs`
3. **Phase C:** Create `domain/space.rs` — a Space aggregate that ties together doc, grants, watcher, sync
4. **Phase D:** Move stores to `store/` directory (mechanical rename)
5. **Phase E:** Create `protocol/` and move `entitlement_claim.rs` + add `blob_auth.rs`

Each phase is independently committable and testable. No phase requires the others to be complete.

---

## Part 5: The Space Concept — Detailed Domain Model

### Space Aggregate

```rust
/// A Space is the core sharing unit — a mutable, access-controlled content collection.
/// Analogous to a "torrent" in BitTorrent, but mutable and permission-gated.
///
/// Identity: NamespaceId (stable, cryptographic, never changes)
/// Content: iroh-docs entries (file:{path} → BLAKE3 hash)
/// Access: Cedar entitlements (Read, Write, future: Store)
struct Space {
    /// Stable identity — derived from iroh-docs namespace keypair
    id: NamespaceId,
    /// Human-readable name (stored as meta:name in the document)
    name: String,
    /// Local capability for this space (Read or Write)
    capability: CapabilityKind,
    /// Local root path on filesystem (if materialized)
    root_path: Option<PathBuf>,
    /// Whether we are the creator (Write + first author)
    is_owner: bool,
}
```

### Space Lifecycle

```mermaid
stateDiagram-v2
    [*] --> Created: owner creates space
    Created --> Active: watcher started + first sync
    Active --> SharedRead: issue Read ticket
    Active --> SharedWrite: issue Write ticket
    SharedRead --> Active: ticket revoked / expired
    SharedWrite --> Active: ticket revoked / expired
    Active --> Paused: owner pauses sync
    Paused --> Active: owner resumes
    Active --> Removed: owner removes space
    Removed --> [*]

    [*] --> Joining: joiner accepts ticket
    Joining --> Syncing: import succeeds
    Syncing --> Synced: all content downloaded
    Synced --> Syncing: new content from owner
    Syncing --> Disconnected: owner offline
    Disconnected --> Syncing: owner returns
    Synced --> Left: joiner removes
    Left --> [*]
```

### How Spaces Compose with Multi-Source

When Carol receives Space X from both Alice and Bob:

```mermaid
graph TD
    subgraph "Carol's Node"
        S[Space X<br/>NamespaceId 0xABC]
        R[Content Provider<br/>Registry]
        D[iroh-blobs<br/>Downloader]

        S -->|manifest entries| R
        R -->|"hash789 → [Alice, Bob]"| D
    end

    subgraph "Alice's Node"
        SA[Space X replica]
    end

    subgraph "Bob's Node"
        SB[Space X replica]
    end

    D -.->|download hash789| SA
    D -.->|fallback / parallel| SB
```

Carol has **one Space X** (single iroh-docs document, merged via CRDT) with **two content providers** (Alice and Bob). The ContentProviderRegistry tracks that both can serve blobs. The Downloader tries both when fetching missing content.

---

## Part 6: Summary of Deliverables

### New Artifacts Created

| Artifact         | Path                                                                 | Purpose                                         |
| ---------------- | -------------------------------------------------------------------- | ----------------------------------------------- |
| Auth requirement | `requirements/[User-story-6]continuous-authorization-enforcement.md` | 5-phase auth hardening with acceptance criteria |
| This analysis    | `spdd/analysis/GGQPA-XXX-202605031600-[Analysis]-v2-...`             | Package concept, auth stack, repo structure     |

### Recommended Execution Order

| Priority | Item                                              | Blocks                            |
| -------- | ------------------------------------------------- | --------------------------------- |
| **P0**   | Continuous auth Phase 1 (revocation takes effect) | Secure deployment                 |
| **P0**   | Extract `services/auth_service.rs`                | Repo structure + auth requirement |
| **P1**   | Define Space domain type                          | Package concept + multi-source    |
| **P1**   | Build ContentProviderRegistry                     | Multi-source download             |
| **P1**   | Continuous auth Phase 2 (periodic re-validation)  | Time-bounded entitlements         |
| **P2**   | Extract `services/sync_service.rs` from shares.rs | Code health                       |
| **P2**   | Multi-provider blob downloads                     | Failover + speed                  |
| **P3**   | Conflict detection (multi-author same key)        | Data safety                       |
| **P3**   | Blob-level share ACL (auth Phase 3)               | Defense in depth                  |

### Rejected Approaches

| Approach                               | Why Rejected                                                                 |
| -------------------------------------- | ---------------------------------------------------------------------------- |
| **DHT for peer discovery**             | Invitation-only model eliminates need; local registry sufficient             |
| **New identity scheme**                | NamespaceId already provides stable, cryptographic identity                  |
| **Immutable packages with versioning** | Adds complexity without benefit — iroh-docs CRDT handles mutability natively |
| **Shared AuthorId for privacy**        | Sacrifices per-author attribution; AuthorId→NodeId mapping is already opaque |
| **Big-bang repo restructure**          | Risk of regression; incremental 5-phase migration is safer                   |

---

## Related Artifacts

- V1 analysis: `spdd/analysis/GGQPA-XXX-202605031500-[Analysis]-project-assessment-and-trusted-peer-design.md`
- Auth requirement: `requirements/[User-story-6]continuous-authorization-enforcement.md`
- Content sharing design: `spdd/analysis/01-content-sharing-design.md`
- Backup space vision: `spdd/analysis/02-backup-space-design.md`
- Ticket architecture: `spdd/analysis/08-ticket-architecture-design.md`
- Connection security: `spdd/analysis/03-connection-security-design.md`
