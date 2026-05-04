# Spec: Space Identity

> Living specification — always reflects current expected behavior.
> Updated in the same PR that changes behavior.

## § Space Is the Core Domain Unit

<!-- Informed by: docs/01-content-sharing.md, analysis V2 -->

A **Space** is a named, mutable, access-controlled content graph. Each Space has:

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

When a Space is created:

1. A new iroh-docs document is created
2. `meta:name` and `meta:createdAt` are written as document entries
3. The root path (if provided) is validated against system mount restrictions
4. If a root path is provided, bidirectional sync starts (watcher + read-sync)
5. A `ShareCreated` activity event is recorded
6. The Space is immediately visible in the shares list

The root path is **not** written to the iroh document (to avoid leaking the owner's local filesystem path to peers). It is persisted in the local SQLite mirror config.

## § Space Listing

<!-- Informed by: [User-story-3] -->

`GET /api/sharesList` returns all locally-known Spaces. For each Space:

- The `root_path` prefers the locally-persisted mirror root (correct for both owner and joiner) over the doc's `meta:rootPath` (which is the owner's local path and meaningless on other peers)
- Capability is reported as "Read" or "Write"

## § Space Removal

<!-- Informed by: [User-story-3] -->

When a Space is removed:

1. The iroh document is dropped locally
2. All pending tickets for the Space are revoked (cascade to entitlements)
3. The file watcher for the Space is stopped
4. A `ShareRemoved` activity event is recorded

## § Capability Levels

<!-- Informed by: docs/01-content-sharing.md -->

Two capability levels exist:

- **Read**: consume/sync shared state without write authority. Owner-side deletes, edits, and renames propagate to the reader's mirrored view. Reader-local extra files remain local-only.
- **Write**: full write authority for the Space. Enables bidirectional sync.

## § Root Path Validation

<!-- Informed by: [User-story-3] -->

Root paths are validated before use:

- System mount points (e.g., `/`, `/boot`, `/proc`) are rejected for share source
- System mount points are rejected for download targets
- Path validation uses `fs::validate_root_path()` with a purpose parameter (`ShareSource` or `DownloadTarget`)

## § Local Mirror File Conflict Rule

<!-- Informed by: docs/01-content-sharing.md -->

A Read-capability peer may keep local-only files in the same filesystem directory as the synchronized mirror. If the owner later publishes a shared file at the same relative path:

1. The application MUST NOT overwrite the peer's local-only file
2. The application MUST NOT silently rename either file
3. The application MUST raise an error-level synchronization conflict
4. Synchronization for that conflicted path remains incomplete until the user resolves the conflict
5. Unrelated paths continue syncing when safe
