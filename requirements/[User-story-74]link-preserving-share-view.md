# User Story 74: Link-preserving share view and per-peer path mapping

## Status

State: Deferred
Readiness: Distant future. Design direction only, no concrete implementation plan yet. Needs a deeper design pass on how the wire protocol represents links (as first-class entries vs. resolved content) before any estimation is honest.
Related: Story 71 (cross-OS path policy) — explicitly out of scope there ("Sharing symlinks as links"), but a natural extension.

## Story

As a user who shares a directory whose contents are mostly symbolic or hard links (for example, a media library organized with links instead of copies), I want peers who receive the share to see the directory the way I see it — a logical structure of links, not a flattened tree of copied files — and optionally, to map that logical view back onto my own local filesystem however I choose (real links, bind-mounts, or different local paths per source directory).

## Problem

- Today the watcher ignores symbolic links entirely (`follow_links(false)`), so a link-heavy directory either syncs incompletely or gets skipped with only a warning.
- Hard links are invisible at the protocol level: the same inode is copied as separate independent files, so a peer gets a duplicated file instead of a shared-inode link, and any local edit to one copy does not propagate to the "other" (which is really the same file on the sharer's side).
- There is no wire concept of "this entry is a link pointing at X" versus "this entry is content", so a receiver has no way to decide between (a) resolving the link and fetching real content (default today, roughly), (b) recreating the link locally, or (c) mapping the link's target to a completely different local path (bind-mount style).
- Per-source-directory path mapping (so that a peer can say "the sharer's `/mnt/media` shows up on my machine as `/data/media`") does not exist; everything is mirrored into one flat or nested mirror root determined by the sync protocol, not by the receiver's local layout preferences.

## Desired Outcome

- Wire protocol distinguishes **link entries** from **content entries**:
  - symbolic link: its existence and logical target (as descriptive metadata only — never a target the receiver is asked to follow or recreate)
  - hard link: reference to an already-synced content identity (same blob/inode group), i.e. a pointer into the same share, not a foreign path
  - regular file: content hash
- **A link from the source is never recreated as a real filesystem link at the receiver.** This is a hard rule (owner, 2026-10-25). The link's type and logical target are surfaced as information (so the share's logical tree is understandable in the UI), but materialization policy options are strictly limited to:
  1. resolve to a content copy (safe default),
  2. skip materializing entirely, leaving a link stub visible in the tree,
  3. **the receiver's own local link**, created by the receiver's own explicit local action (their choice of target path), never auto-generated from the source's target.
- Optional per-peer **path mapping**: a receiver-side setting "share X's `/a/b` maps to my local `/c/d`" so a peer who doesn't want a flat mirror can align the logical share onto their own filesystem layout (bind-mount, or truly relocated directory). This is the receiver's own local decision — it does not inherit or trust any target the source specified.
- Hard links become "content deduplication that survives as a logical link": two names for one inode on the sharer stay one content identity on the wire; at the receiver this is materialized per the same policy above (content copy by default; a real hardlink only if the receiver opts in and only between two entries inside the same share — never pointing outside it).
- Existing default behavior (flatten links into content copies) remains the safe fallback for peers that don't opt into any link-aware behavior.

## Migration Plan

1. Design pass on wire format: how a link entry is represented alongside/instead of a `file:` content entry without breaking peers running older builds (protocol compatibility).
2. Decide identity semantics for hard links: what "the same content identity" means in the iroh-docs/BLAKE3 model (is it the blob hash? a new "inode group" concept?).
3. Security review of link targets as a new attack surface: a malicious peer could point a symlink anywhere on the receiver's filesystem, and per-peer path mapping could redirect writes outside intended boundaries. This intersects directly with the cage-escape threat model from Story 71 and must not reopen holes that story closes.
4. Producer-side: watcher learns to represent links (not just skip them) without following them by default (which would duplicate or loop).
5. Receiver-side: materialization policy per share, path-mapping UI/UX.
6. Default behavior and migration: existing shares must keep working unchanged (link flattening) unless the user opts in.

## Verification

- A test share containing symlinks and hard links replicates its logical structure to a peer in link-preserving mode.
- A peer without link-preserving mode enabled sees the same content as today (flattened).
- Path mapping resolves correctly and never lets a mapped path escape the intended target root.

## Risks

- **Security:** link targets and path mapping are new ways to write outside a mirror root. Any design must be reviewed against the Story 71 cage-escape threat model before implementation, not after.
- **Complexity:** this touches the wire protocol, the watcher, the materializer, and introduces user-facing policy choices. It is not a small feature.
- **Portability:** hard links and symlinks mean different things on Windows (junctions, reparse points) and across SMB/NFS mounts.
- **NAS interplay:** Synology/QNAP/TrueNAS often use symlinks or bind mounts for storage pools; link-preserving mode could interact unexpectedly with these.

## Out of Scope

- Editing through a link (a peer editing "through" a symlink as if it were a real directory) — that's a much deeper semantic question, separate from just seeing and materializing links.

## Acceptance Criteria

1. **Given** peer A shares a directory containing symlinks and hard links
   **When** peer B joins with link-preserving mode off
   **Then** peer B sees the same content tree as today (links resolved/flattened to content copies), no regression.

2. **Given** the same share
   **When** peer B joins with link-aware mode on
   **Then** the logical link structure is visible to peer B (as a link stub or in the UI tree), but no real filesystem symlink or hardlink is created from the source's link target — only a content copy, a skipped stub, or a peer-authored local link chosen entirely by peer B.

3. **Given** a peer with a path-mapping rule "share X's `/a/b` maps to my local `/c/d`"
   **When** sync runs
   **Then** content is materialized under `/c/d`, and no write ever occurs outside the mapping's declared target root. This mapping is peer-authored and never inherits any target path the source specified.

4. **Given** a sharer whose directory contains a symlink pointing to `/etc/passwd` (or any arbitrary target outside the share)
   **When** any peer syncs
   **Then** that target is never written to, never followed, and never recreated as a link on the peer's filesystem — under any policy setting.
