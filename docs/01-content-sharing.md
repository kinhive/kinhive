# Part 1: Content Sharing (R/O and R/W)

> **Status: Design document — not yet implemented.** The features described here (per-peer R/O vs R/W enforcement, CRDT-based merging of multi-author documents) have no current backend implementation. The backend supports creating shares and generating tickets, but per-request permission enforcement and CRDT merge are not built yet.

## Concept: Directional Trust

Trust relationships are **per-directory, directional, and independent**:

- **Alice → Bob**: Alice allows Bob to read "Venice Trip"
- **Bob → Alice**: Bob disallows Alice to read his copy of "Venice Trip"
- **Result**: Bob can see Alice's content, but Alice cannot see Bob's additions

This enables scenarios where:

- Alice shares documents with Bob (R/O)
- Bob receives a synchronized mirror of Alice's shared state
- Bob may keep additional local-only files in the same filesystem directory
- Those local-only files never synchronize back to Alice through the shared Read capability
- Carol might be bidirectional with Alice but unidirectional with Bob

## Capability Invitation Requirements

The sharing model is ticket-first and does not require pre-registration of the
invitee identity.

1. **No pre-known invitee node ID for invites**
  - Owners can mint both Read and Write tickets without knowing who will join.
  - Capability is bound to the ticket, not to a pre-declared recipient node.
2. **Join-time identity discovery**
  - Peer node IDs are learned during/after successful join and connection.
  - Any local allowlists/audit records are post-join operational state, not a
    prerequisite for issuing invitations.

## Capability Surface (Current + Future)

At present, only two capability classes are defined:

- **Read**: consume/sync shared state without write authority; owner-side deletes, edits, and renames propagate to the reader's mirrored view, while reader-local extra files remain local-only
- **Write**: full write authority for the share

This surface is intentionally extensible. Future capability variants may add
finer restrictions, for example:

- Expiring write capability (time-bounded)
- Append-only capability (add allowed, edit/remove denied)
- Policy-scoped write capability (limited paths, object classes, or operations)

Design constraint: future capability variants must remain backward-compatible at
the ticket and replication layers, with unsupported variants failing closed.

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

    Note over A,C: Bob mirrors shared state; Carol can contribute

    Note over B: Bob's Local State (R/O Mirror + Local Extras)

    A->>A: Delete old photo "IMG_001.jpg"
    A->>A: Rename "beach.jpg" -> "beach-2024.jpg"
    A->>B: Sync updated document state
    B->>B: Applies delete + rename locally<br/>(mirror follows Alice's state)
    B->>B: Add local file "Bob_private_beach.jpg" beside mirror
    B->>B: ❌ Local extra does not sync to Alice or Carol

    Note over C: Carol's Local State (R/W)

    C->>C: Import new photo locally<br/>("Carol_sunset.jpg")
    C->>C: Create entry signed by Carol<br/>(in Document "Venice2024")
    C->>A: Sync Document update<br/>(Carol has write access)
    A->>A: Verify Carol's signature & accept<br/>Carol as contributor
    A->>A: Store Carol's entry<br/>(now in Alice's Document)
    A->>B: Sync updated owner-visible state<br/>(including Carol's accepted changes)
    C->>A: Request Alice's latest state
    A->>C: Send all updates<br/>(including other contributors)
    C->>C: Carol's Document now has<br/>Alice's photos + Carol's photos

    Note over A,C: Result: Owner-visible state + mirrored readers + writable collaborators

    A->>A: Alice's view:<br/>• Alice's photos<br/>• Carol's photos<br/>• NO Bob local-only extras
    B->>B: Bob's view:<br/>• Mirrored Alice/Carol shared state<br/>• Bob's local-only extras in same directory
    C->>C: Carol's view:<br/>• Alice's photos<br/>• Carol's photos<br/>• Can continue writing
```

## Conflict Resolution: Asymmetric Multi-Contributor Scenario

**Scenario:**

- Alice creates "Venice2024" (R/W to Carol, R/O to Bob)
  - Bob keeps extra local-only files next to his mirrored copy
- Carol adds photos and syncs with Alice
- Alice syncs new updates

```
Document State Timeline:

Alice's Version (ground truth):
├── photo_001.jpg (Alice's original)
├── Carol_sunset.jpg (Carol added, synced to Alice)
├── Carol_selfie.jpg (Carol added, synced to Alice)
└── [CRDT metadata]: author=Carol, timestamp=T2, timestamp=T3

Bob's Version (mirrored + local extras):
├── photo_001.jpg (from Alice)
├── Carol_sunset.jpg (from shared state)
├── Carol_selfie.jpg (from shared state)
├── Bob_beach.jpg (Bob local-only file, NOT synced)
├── Bob_dinner.jpg (Bob local-only file, NOT synced)
└── [local-only filesystem entries outside replicated shared state]

Carol's Version (synced with Alice):
├── photo_001.jpg (Alice's original)
├── Carol_sunset.jpg (Carol added)
├── Carol_selfie.jpg (Carol added)
└── [CRDT metadata]: synchronized with Alice
```

### Conflict Resolution Strategy

1. **Bob's Local Extras Usually Don't Conflict**
  - Bob has R/O access to Alice's Document
  - Alice/Carol shared-state changes still mirror onto Bob's shared view
  - Bob's extra local files do not propagate into the shared document
  - Alice never sees "Bob_beach.jpg"
  - Exception: if Alice later introduces a shared file whose path collides with Bob's existing local-only file, synchronization must stop with an error-level local conflict instead of overwriting either side silently

2. **Carol's Additions Integrate Cleanly** (CRDT merge)
   - Both Alice and Carol can write
   - CRDT (Conflict-free Replicated Data Type) handles concurrent edits
   - Merge strategy: Last-Write-Wins (LWW) for same key
   - Tombstones for deletes (mark as deleted, don't remove)
   - No data loss

3. **Bob Later Gets R/W Access** (hypothetical)
  - Old Bob local-only extras remain local unless explicitly imported into shared state
   - New Bob edits propagate to Alice & Carol
   - Carol sees Bob's new content immediately
   - Alice can choose to sync with Carol (pulling Bob's content transitively)

## Local Mirror File Conflict Rule

Corner case: a Read-capability peer may keep local-only files in the same
filesystem directory as the synchronized mirror. If the owner later publishes a
shared file at the same relative path, the mirror cannot be updated safely.

Example:

- Bob has a local-only file `asd.qwe` in his mirrored directory.
- Later, Alice adds a shared file also named `asd.qwe`.

Required behavior:

1. The application must not overwrite Bob's local-only file.
2. The application must not silently rename either file.
3. The application must raise an **error-level synchronization conflict** to Bob.
4. Synchronization for that conflicted path remains incomplete until the user resolves the conflict.

Recommended resolution model:

- Mark the path as conflicted in sync state.
- Continue syncing unrelated paths when safe.
- Present an explicit user-facing conflict explaining that a local-only file blocks the incoming shared path.
- Require user action before the shared `asd.qwe` can be materialized locally.

## Content Addressing & Filename Collisions

### The Problem

When multiple trusted peers add files with identical names to a shared
directory, what does Alice see?

**Example Scenario:**

- Alice (R/O) ← Bob (R/O) adds "photo1.jpg" (content hash: abc123...)
- Alice (R/W) ← Carol (R/W) adds "photo1.jpg" (content hash: def456...)

### Solution: Content-Addressed Blobs + CRDT Metadata

Iroh's approach:

1. **Blob Layer (Content):**
   - Bob's photo1.jpg → blob abc123... (immutable, content-addressed)
   - Carol's photo1.jpg → blob def456... (immutable, content-addressed)
   - **Both blobs exist independently** in the document

2. **Metadata Layer (Directory Listing):**
   - Uses CRDT (Conflict-free Replicated Data Type)
   - Each peer's write is tagged with `(peer_id, timestamp, content_hash)`
   - Carol's write: `(carol_id, ts2, def456...)`
   - Bob's write: `(bob_id, ts1, abc123...)`

3. **What Alice Sees:**
   - **Both files exist** in the "Venice Photos" document
   - Filename collision is resolved by showing:
     - `photo1.jpg` (Carol's version - newest or highest peer priority)
     - `photo1.jpg (Bob's copy)` or `photo1.jpg~bob_id` (variant naming)
   - Full history is available if Alice queries the document
   - Alice can access both blobs via their content hashes

### Implementation Details

```rust
// Conceptual CRDT entry for directory
struct DirectoryEntry {
    filename: String,
    content_hash: Hash,
    author: PeerId,
    timestamp: u64,
    write_permission: bool,  // who wrote it
}

// Alice's view of "Venice Photos" contains:
vec![
    DirectoryEntry {
        filename: "photo1.jpg",
        content_hash: Hash("def456..."),  // Carol's version (newer)
        author: carol_id,
        timestamp: 1000,
        write_permission: true,
    },
    DirectoryEntry {
        filename: "photo1.jpg",  // SAME NAME, different author
        content_hash: Hash("abc123..."),  // Bob's version
        author: bob_id,
        timestamp: 999,
        write_permission: false,
    },
]
```

### Collision Resolution Strategies

**Option A: Timestamp-based (default)**

- Newest write wins for the "primary" slot
- Older writes get a suffix or are moved to `.conflicts/` folder
- Alice sees: `photo1.jpg` (Carol's), `photo1.jpg~bob_1000` (Bob's)

**Option B: Peer-priority based**

- Configure trust hierarchy: Carol > Bob > Others
- Carol's write always wins the primary slot
- Bob's write moves to `.by_bob/photo1.jpg`

**Option C: All variants visible**

- Show all versions without hiding:
  - `Venice Photos/photo1.jpg` → Carol's blob
  - `Venice Photos/photo1.jpg` → Bob's blob (second entry in list)
- Client UI renders both with metadata (author, timestamp)

**Option D: User decision (conflict marker)**

- Iroh marks as conflict: `photo1.jpg.conflict`
- Alice must manually decide which to keep
- Prevents silent data loss

### Why This Works

1. **No data loss** - Both photos are preserved
2. **Verifiable** - Content hashes prove authenticity
3. **Auditable** - Full history shows who wrote what, when
4. **Bandwidth efficient** - Identical content (same hash) isn't re-downloaded
5. **Works across trust levels** - Bob's R/O mirror and Carol's R/W collaboration are both reflected accurately

### Recommendations

For your use case (collaborative photo sharing):

- **Use Option A (timestamp)** - Newest photo is primary, older moved to
  `.conflicts/`
- **Keep full history** - Users can browse `photo1.jpg~bob_1000` to see
  alternatives
- **Warn on collision** - Notify Alice that multiple versions exist
- **Deduplication** - If they're actually the same photo, Iroh's
  content-addressing handles it automatically (single blob, multiple metadata
  entries)

### Special Case: Identical Content, Different Names

If Bob uploads photo with hash `abc123...` as `photo.jpg` and Carol uploads the
exact same file as `photo1.jpg`:

- Only one blob stored (content-addressed deduplication)
- Directory has two entries pointing to same hash:
  - `photo.jpg` → abc123...
  - `photo1.jpg` → abc123...
- Alice sees both filenames, storage is not duplicated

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

## Implementation Considerations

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

### Key Properties

- **Read mirrors stay in sync with owner state** - Deletes, edits, and renames replicate downward to R/O peers
- **Reader-local extras stay local** - Extra files in the same directory do not sync upward through a Read capability, but they can block sync if they collide with an incoming shared path
- **Path collisions are error-level conflicts** - If a local-only reader file and incoming shared file claim the same relative path, the app must surface a synchronization error instead of silently overwriting/renaming
- **Per-author entry signing** - Proves who contributed what
- **CRDT semantics** - Concurrent writes from different peers always merge
  deterministically
- **Asymmetric visibility** - Alice doesn't see Bob's local-only extras

## Native Rust and Incremental/Differential Sync

By migrating to a Native Rust backend built on `iroh-docs` and `iroh-blobs`, we enable efficient differential syncing of mutable files.

### The Problem with Whole-file Syncs
If Alice makes a 1MB change to a 5GB video file, sending the entire 5GB file again is prohibitively expensive.

### The Iroh Native Solution
The native architecture solves this using a two-layered approach:

1. **The Mutable Layer (`iroh-docs`)**: Acts as a live, CRDT-based key-value store for file metadata.
2. **The Immutable Layer (`iroh-blobs`)**: Handles the actual file bytes, chunking them efficiently using verifiable Bao trees.

**Differential Sync Flow**:
- When Alice updates the 5GB video file, the new file state is imported into `iroh-blobs`.
- Because Iroh chunks data, only the new chunks get unique Content IDs (CIDs).
- Alice updates the Document (`iroh-docs`): `{"filename": "video.mp4", "hash": <NEW_BLOB_HASH>}`.
- Bob receives the Document update instantly (metadata is tiny).
- Bob requests `<NEW_BLOB_HASH>`. Thanks to the underlying Bao chunks, Iroh intelligently streams *only* the new chunks Bob doesn't already have, recreating the 5GB file with negligible bandwidth.
