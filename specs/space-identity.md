# Spec: Space Identity

> Living specification — always reflects current expected behavior. Updated in the same PR that changes behavior.

## § Space Is the Core Domain Unit

<!-- Informed by: spdd/analysis/01-content-sharing-design.md, analysis V2 -->

A **Space** is a named, access-controlled content graph, either owned or frozen; only an owned Space is mutable. Each Space has:

- A stable cryptographic identity (`NamespaceId` from iroh-docs keypair)
- A human-readable name (stored as `meta:name` in the iroh document)
- A creation timestamp (stored as `meta:createdAt`)
- An optional local filesystem root path (private to this node)
- A capability level (Read or Write)

The `NamespaceId` never changes regardless of content mutations — it IS the stable identity.

### Current Simplification

The current implementation enforces **1 Space = 1 filesystem root path**. This is an intentional simplification. The Space concept is designed to expand:

- A Space may reference **multiple filesystem paths or individual files** in the future.
- A single filesystem path or file may belong to **multiple Spaces** simultaneously.
- The `NamespaceId` remains the stable identity regardless of how many paths a Space spans.

Implementation and API changes to support multi-path Spaces are out of scope until the domain model requires it. When expanding, the iroh document key schema (`file:{rel_path}`, `meta:file:{rel_path}`) and `mirror_state` entries will need to accommodate per-root-path prefixes or a source-reference indirection layer.

## § Space Creation

<!-- Informed by: [User-story-3] -->

When a Space is created (`POST /api/shareCreate`):

1. A new iroh-docs document is created
2. A fresh per-space `AuthorId` is generated via `docs.author_create()` and persisted in the `space_authors` table
3. `meta:name` and `meta:createdAt` are written using the per-space author
4. The root path (if provided) is validated against system mount restrictions
5. If a root path is provided, bidirectional sync starts (watcher + read-sync)
6. A `ShareCreated` activity event is recorded
7. The Space is immediately visible in the shares list

The root path is **not** written to the iroh document (to avoid leaking the owner's local filesystem path to peers). It is persisted in the local SQLite mirror config.

## § Per-Space Author Identity

<!-- Informed by: [User-story-7] Phase 1 -->

Each Space uses a dedicated `AuthorId` for all document writes. This prevents cross-space correlation by peers with access to multiple Spaces.

### Author Resolution

When writing to a Space, the system resolves the author via:

1. **Lookup**: Check `space_authors` table for a stored per-space author
2. **Error**: If no per-space author exists, return an error — every space must have one

All spaces are created with a per-space author. There is no fallback to `author_default()`.

### Storage

Per-space authors are stored in the `space_authors` table in the mirror-state SQLite database:

```sql
CREATE TABLE space_authors (
    share_id   TEXT NOT NULL PRIMARY KEY,
    author_id  TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);
```

### Privacy Model

Without per-space authors, a peer with read access to Spaces X and Y sees the same `AuthorId` in both, revealing that the same node wrote in both spaces. With per-space authors, each space has a unique author, preventing this correlation.

## § Space Listing

<!-- Informed by: [User-story-3] -->

`GET /api/sharesList` returns every locally-known Space that is not removed (SPACE-004). For each Space:

- The `root_path` is the locally-persisted mirror root (private to this node, correct for both owner and joiner); the iroh document never carries a root path
- Capability is reported as "Read" or "Write"

## § Space Removal

<!-- Informed by: [User-story-3] -->

Space removal (`POST /api/shareRemove`) ends a Space on this node: it stops syncing, revokes access and releases the node's own storage for the Space. It never touches the user's files (see § Space Purge for the one step that does).

1. Every `Pending` and `Claimed` ticket for the Space is revoked (cascade to entitlements)
2. Every peer grant on the Space is revoked; peers left with no grant on any other Space lose their whitelist entry
3. The file watcher and read-sync for the Space are stopped, and its blob-share index and content-provider entries are dropped
4. A `ShareRemoved` activity event is recorded

### Removal Across Restart

**SPACE-004.** Removal persists across a backend restart: a removed Space MUST NOT appear in `GET /api/sharesList`, MUST NOT re-register live doc sync, MUST NOT restart its watcher or read-sync, and its blob-share index entries MUST NOT be rebuilt at startup. The persistent removal marker is the share's `sync:` event stream reaching `AllSyncStopped`, dual-written at removal; startup resume paths MUST skip every Space carrying that marker. <!-- invariant: SPACE-004 -->

**SPACE-011.** Removal releases the node's own storage for the Space, and does so whether or not the request asks for the user's files to be deleted: the Space's local state (its projection rows, its joined ticket and its entry in the node's Space store) is deleted, and every blob hash the Space referenced becomes a reclamation candidate under `SPACE-009`. The removal is terminal for the namespace id (`SPACE-008`), so retained bytes are data no code path can reach again. What removal MUST NOT do is touch the user's files: an owned Space's source directory stays as it is, and a joined Space's materialized files stay until a purge asks for them. <!-- invariant: SPACE-011 -->

## § Space Purge

<!-- Informed by: Story 86 (#200) -->

`POST /api/shareRemove` with `"purge": true` runs the full removal above and additionally deletes what the Space materialized on this node. `purge` defaults to `false`, so a caller that only wants the Space gone keeps every file.

1. For a joined Space only, deletes the mirrored files from its target directory

**SPACE-005.** Purging a joined Space MUST delete the files the mirror materialized, prune the directories that emptied, and remove the target directory itself when nothing else is left in it. Files the user keeps beside the mirror (see § Local Mirror File Conflict Rule) MUST survive, and the target directory then stays. Neither the directory nor any sync work for the Space may reappear after a restart. <!-- invariant: SPACE-005 -->

**SPACE-006.** Purging an owned Space MUST NOT touch its source directory; only the node's local state for the Space is deleted. <!-- invariant: SPACE-006 -->

**SPACE-007.** A removal or purge is local to the peer that invoked it: it does not notify other peers and does not delete data on them. A joiner purge leaves the owner's tickets and grants untouched; an owner purge does not remove the Space from its joiners, which keep a replica that can no longer sync from the owner. <!-- invariant: SPACE-007 -->

**SPACE-008.** A removed or purged Space is terminal for its namespace id on that peer: redeeming an invite for it MUST be refused with `409 Conflict` instead of silently re-importing a Space that startup would never resume. <!-- invariant: SPACE-008 -->

**SPACE-009.** A removal reclaims the Space's blob bytes. Before the Space's local state is deleted it captures every hash the Space references — the content entries its manifest of record holds and the content hashes its mirror projection recorded — and the store then deletes exactly those hashes that no surviving Space references. A hash a surviving Space still references, and a blob held by an in-flight transfer (the blob store's temporary tags), stay in the store. Bytes orphaned by any path other than a removal are never reclaimed. <!-- invariant: SPACE-009 -->

**SPACE-010.** Reclamation is asynchronous and logged: it must not add a synchronous sweep to the removal request. The candidate set is persisted before the Space's local state is deleted, so a reclamation interrupted by a restart resumes on the next run. If the hashes surviving Spaces reference cannot be enumerated, the run deletes nothing and keeps the candidates for a later attempt — an incomplete protection map never reaches the sweep. <!-- invariant: SPACE-010 -->

**SPACE-012.** A staged plan the collector never executes MUST become visible without an operator inspecting the store. The reclaimer records the timestamp of its last completed run and reads the age of the oldest staged plan; a plan older than `BLOB_RECLAIM_STALL_INTERVALS` sweep intervals (default 15) is reported as exactly one activity event per plan — never one per tick — and the diagnostics bundle carries the same age. Detection only: a reported stall MUST NOT change what a sweep does or delete anything. <!-- invariant: SPACE-012 -->

Bound tests: `packages/backend/tests/blob_reclaim.rs` (`blob_reclaim_reports_a_stalled_plan_once_past_the_threshold`, `blob_reclaim_reports_each_stalled_plan_on_its_own`), `packages/backend/tests/api_diagnostics.rs` (`api_diagnostics_bundle_carries_the_oldest_staged_plan_age`), `packages/backend/src/services/blob_reclaim.rs` (`a_completed_run_records_its_timestamp`, `the_stall_threshold_is_counted_in_sweeps`).

A removal therefore guarantees both halves: the Space's blobs are no longer indexed, authorised or served, and their bytes are removed from the store unless a surviving Space references them.

## § Space Engine

<!-- Informed by: spdd/prompt/GH-451-202612140115-[Canvas]-rung-4-manifest-log-and-key-service.md -->

**SPACE-013 (MUST).** A Space is born v1 or v2 and keeps its engine; an owned v2 Space has a random `K` as its id, creates no `iroh-docs` document, accepts no Write grant, and its invite carries no `DocTicket`. An engine flag at the node decides only whether a new Space may be created as owned v2; it never converts an existing Space. Bound tests: `v2_space_creates_no_docs_namespace`, `v2_invite_carries_no_doc_ticket`, `v2_space_refuses_a_write_invite`. <!-- invariant: SPACE-013 -->

**SPACE-016 (MUST).** A node refuses to start while the snapshot of an owned v2 Space is missing or unreadable in its blob store: signing over the gap would publish deletions. The error names the Space, the blob and the ways out — restoring the whole data directory from one backup, or moving the Space's key file away, after which the node starts and the Space can be removed. <!-- invariant: SPACE-016 -->

- Bound test: `packages/backend/tests/space_v2.rs::missing_owner_page_refuses_to_sign`.
- Bound test: `packages/backend/tests/space_v2.rs::a_damaged_snapshot_page_is_named_in_the_startup_error`.
- Bound test: `packages/backend/tests/space_v2.rs::a_damaged_owned_space_is_given_up_by_moving_its_key_file`.

## § Zero-Byte File Handling

<!-- Informed by: spdd/prompt/GH-451-202612140115-[Canvas]-rung-4-manifest-log-and-key-service.md -->

**SPACE-015 (MUST).** On owned v2 Spaces an empty file is an entry with no blob; the v1 zero-byte null sentinel does not apply. Bound test: `written_empty_is_not_a_tombstone`. <!-- invariant: SPACE-015 -->

## § Capability Levels

<!-- Informed by: spdd/analysis/01-content-sharing-design.md -->

Two capability levels exist:

- **Read**: consume/sync shared state without write authority. Owner-side deletes, edits, and renames propagate to the reader's mirrored view. Reader-local extra files remain local-only.
- **Write**: full write authority for the Space. Enables bidirectional sync.

**SPACE-014 (MUST).** A Fetch-only capability level exists for owned v2 Spaces at the service layer: its cycle-0 window carries `{Fetch}` and no `Read`; the offer flow and its HTTP/UI surface stay out of the service layer. Bound test: `fetch_only_grant_mints_a_fetch_window`. <!-- invariant: SPACE-014 -->

## § Root Path Validation

<!-- Informed by: [User-story-3] -->

Root paths are validated before use (`POST /api/validatePath` reports the verdict for a candidate path):

- System mount points (e.g., `/`, `/boot`, `/proc`) are rejected for share source
- System mount points are rejected for download targets
- Path validation uses `fs::validate_root_path()` with a purpose parameter (`ShareSource` or `DownloadTarget`)

## § Local Mirror File Conflict Rule

<!-- Informed by: spdd/analysis/01-content-sharing-design.md -->

A Read-capability peer may keep local-only files in the same filesystem directory as the synchronized mirror. If the owner later publishes a shared file at the same relative path:

1. **SPACE-001.** The application MUST NOT overwrite the peer's local-only file <!-- invariant: SPACE-001 -->
2. **SPACE-002.** The application MUST NOT silently rename either file <!-- invariant: SPACE-002 -->
3. **SPACE-003.** The application MUST raise an error-level synchronization conflict <!-- invariant: SPACE-003 -->
4. Synchronization for that conflicted path remains incomplete until the user resolves the conflict
5. Unrelated paths continue syncing when safe
