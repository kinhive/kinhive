# User Story 71: Share any file name across operating systems; forbid only cage escapes

## Status

State: In Progress
Readiness: Analysis complete (`GGQPA-XXX-202610250035-[Analysis]-cross-os-path-policy.md`). Landed: slice B1 (TB-DOC-KEY v2 wire grammar, lossless producer, startup audit) and slice B2 (handle-based containment with openat2/RESOLVE_IN_ROOT + RESOLVE_NO_SYMLINKS or O_NOFOLLOW walks, temp-plus-rename writes, PUA name-mapping table, `LocalNamePolicy`, case/normalization collision aliases with the persistent name map and `GET /api/shares/{id}/compat`). The symlink decision is owner-confirmed (OQ 1): symlinks inside the root are refused during materialization and treated as conflicts. Open questions 3, 4 and 5 are implemented as specified in `specs/sync-reconciliation.md` DOC-KEY-004/009/012 (byte-exact producer, wire renames preserved, reserved-name first-character PUA mapping) and stay owner-reviewable at the Canvas. Slices B3 (Windows and macOS materializers plus CI) and B4 (web UI) are follow-up stories.
Related: SEC-003 / PR #28 (`SafeRelativePath`), Story 68 TB-DOC-KEY contract, Story 70 three-peer scenario harness (PR #34). Supersedes staged analysis `GGQPA-XXX-202610242330-[Analysis]-strict-canonical-peer-paths.md`.

## Story

As a Kinhive user on any operating system or NAS, I want to share any file or directory my own system allows, and I want peers on other systems to receive everything they can safely store, with clear warnings instead of silent failures. Malicious peers must still never be able to make my node write outside its mirror folder.

## Problem

- **Legal Linux and macOS names never replicate.**
  - `SafeRelativePath::parse` (`packages/backend/src/sync/safe_path.rs`) rejects every path containing `\` or `:`.
  - Both characters are legal on Linux and macOS.
  - Example: a file such as `meeting 10:30.txt` is emitted by the watcher, rejected by every receiver, and never replicated. The sharer gets no notice (defect D5).
- **The producer rewrites names (D1, D2).**
  - `fs/watcher.rs:169` replaces `\` with `/`, so the Linux file `a\b` becomes the nested path `a/b`.
  - It also uses `to_string_lossy`, so distinct non-UTF-8 names collapse into one key.
  - The consumer side does the same with `from_utf8_lossy` (`services/share_service.rs:240`, D3).
- **Key aliasing (D4).** `a/b`, `a//b`, `./a/b` and `a/b/` are distinct doc keys that all map to one local file. A peer can make one key's delete remove another key's file.
- **Containment gaps (D6, D7).**
  - Writes are made by path after a check (`std::fs::write`, `apply.rs:60`), so:
    - a local hardlink to a file outside the root is written through;
    - a directory swapped for a symlink between the check and the use redirects the write.
- **Case-insensitive targets are unhandled.**
  - Case-insensitive targets include SMB-mounted mirror roots on Synology and QNAP, ZFS `casesensitivity=insensitive`, and macOS.
  - On these targets, `A.txt` and `a.txt` from a Linux sharer silently overwrite each other.

## Desired Outcome

- **Wire grammar v2 (TB-DOC-KEY v2).**
  - `file:` keys carry a canonical, byte-based relative path:
    - non-empty segments separated by single `/`;
    - no leading or trailing `/`;
    - no `.` or `..` segment;
    - no NUL.
  - Bounded by the decided wire limits: 1020 bytes per segment, 16 KiB total, depth 256 (owner, 2026-10-25).
  - `\`, `:`, control characters, trailing dots or spaces, reserved Windows names and non-UTF-8 bytes are **legal** on the wire.
  - Parsing is canonical-only: a non-canonical key is rejected and never normalized.
- **Lossless producer.** The watcher emits the exact local name bytes. It never rewrites `\`, never substitutes U+FFFD, and never normalizes Unicode.
- **Handle-based containment.**
  - All mirror writes, renames, mkdirs and deletes go through a directory handle (`cap-std`). Symlinks are not followed, and resolution cannot leave the root.
  - File content is written to a temp file in the same directory and renamed over the target, so a hardlinked inode is never modified.
- **Name mapping on incapable targets.**
  - Each mirror root is probed for case and normalization sensitivity.
  - A wire path that collides under folding with an existing sibling is materialized under an alias (`<stem> (case conflict N)<ext>`), recorded in a persistent mapping table in `mirror_state`.
  - The watcher reverse-maps aliases, so they never echo back as new keys.
  - Names the filesystem refuses even after mapping are recorded as not materialized. The data stays in the doc and blob store.
- **Warnings, not blocks.**
  - Every alias and every non-materialized entry produces an activity event and a row in a per-share compatibility list exposed by `GET /api/shares/{id}/compat`.
  - Cage-escape keys produce `RejectedUnsafeKey` and a conflict record, as today.

## Migration Plan

1. **Startup audit.** For each share, count existing `file:` keys that v2 rejects (non-canonical forms). Log them and record them as conflicts. Nothing is deleted. Expected count on the current replicas: 0.
2. **Grammar change.** Keys rejected today but valid in v2 (`a:b`, `a\b`) begin replicating to upgraded receivers. Non-upgraded receivers keep skipping them with a conflict row, which is today's behavior. No protocol version bump: the `file:` prefix stays.
3. **Producer fix for `\`.**
   - Trigger: on the first scan after the upgrade, the watcher finds a local file named with `\`, the old rewritten key `file:<with />` exists, and no local file exists at that nested path.
   - Action: the watcher emits a delete for the stale key.
4. **Mapping table.** A new `mirror_state` table is created by a migration. The probe results for each existing mirror root are computed at startup.
5. **Spec update.** Update TB-DOC-KEY in the Story 68 living docs to the v2 grammar, bound to the tests below.

## Verification

- **Table tests on `SafeRelativePath::parse`:**
  - **Accepted:** `a:b`, `a\b`, `C:foo`, `a.`, `a `, `CON.txt`, `x\ny` (control character), NFC and NFD `é`, non-UTF-8 bytes.
  - **Rejected:** empty, `/a`, `..`, `a/../b`, `a//b`, `./a`, `a/`, `a/./b`, NUL, over-limit.
- **Property tests:**
  - On success, `parse` is the identity.
  - No accepted path contains an empty, `.` or `..` segment, or NUL.
  - `wire_path_from_local(local)` round-trips for arbitrary byte names on Unix.
- **Watcher tests.**
  - A tree containing `a\b`, `a:b`, a non-UTF-8 name, NFD and NFC siblings, and a nested directory emits keys that all pass `parse` and are pairwise distinct.
- **Containment tests (Linux):**
  - A symlink to the outside as a parent or as the target is refused.
  - A symlink inside the root is refused, subject to Open Question 1.
  - A hardlink to an outside file is left unchanged after an update.
  - A directory swapped for a symlink during the apply (an injected race via the `FileSystem` seam or a helper thread) does not write outside the root.
- **Collision tests:** on a simulated case-insensitive root (a probe override in tests), `A.txt` then `a.txt` produce one plain file and one alias, a table row and an activity event. A local edit of the alias is emitted under `file:a.txt`.
- **Scenario test (Story 70 harness).** A Linux sharer shares `meeting 10:30.txt`, `a\b`, `A.txt` and `a.txt`. A Linux joiner materializes all four verbatim. A joiner on a case-insensitive root materializes three verbatim plus one alias and lists one compatibility warning.

## Risks

- **Temp-plus-rename drops NAS ACLs and xattrs** (for example Synology ACLs). Mode bits are preserved and xattr copying is best-effort. The rest is unverified on real NAS hardware.
- **`openat2` may be unavailable** under old kernels or Docker seccomp profiles. cap-std falls back to per-component resolution, which is still race-free. The active mode is logged at startup.
- **Losing the mapping table** loses reverse mapping. Mitigation: deterministic re-derivation by forward-mapping manifest keys at rebuild.
- **Windows and macOS remain untested** until the B3 follow-up story adds a CI matrix.

## Out of Scope

- Windows-specific mapping: PUA escaping of `:` `\` `*?"<>|`, control characters, trailing dots or spaces, and DOS device names. Also 8.3 short-name and junction handling. All of this belongs to the B3 follow-up story.
- macOS-specific materializer and CI jobs: B3.
- Web UI for the compatibility list, share-creation portability report and per-share acceptance: B4.
- Sharing symlinks as links; ACL and xattr replication; content-level risks (`.lnk`, `desktop.ini`, macros).
- Implementing the decided default exclusion of NAS metadata directories (`@eaDir`, `#recycle`, `#snapshot`, `.DS_Store`, `Thumbs.db`) — decided (owner, 2026-10-25) as default-excluded at share creation, but the UI control for it lands with B4.

## Acceptance Criteria

1. **Given** a Linux sharer with a file named `meeting 10:30.txt`
   **When** a Linux joiner syncs the share
   **Then** the joiner's mirror contains `meeting 10:30.txt` with identical content, and no conflict is recorded.

2. **Given** a Linux sharer with two files `a\b` and a directory `a` containing `b`
   **When** the watcher scans the share
   **Then** it emits two distinct keys `file:a\b` and `file:a/b`, and a joiner materializes both as distinct files.

3. **Given** a Linux sharer with a file whose name is not valid UTF-8
   **When** a Linux joiner syncs
   **Then** the joiner's file name has the identical bytes, and no U+FFFD substitution occurs on either side.

4. **Given** a peer that publishes the keys `file:a//b`, `file:./a/b` or `file:a/b/`
   **When** the joiner processes them
   **Then** each is rejected as non-canonical, recorded as a conflict and shown as `RejectedUnsafeKey`, and the canonical `file:a/b` entry and its local file are untouched.

5. **Given** a peer that publishes `file:../x`, `file:/etc/passwd`, `file:a/../../x` or a key containing NUL
   **When** the joiner processes it
   **Then** nothing is written outside the mirror root, and the key is rejected and recorded.

6. **Given** a mirror root containing a symlink `link` that points outside the root
   **When** a peer publishes `file:link/x` or `file:link`
   **Then** no file outside the root is created or modified, and the entry is recorded as not materialized with a containment reason.

7. **Given** a mirror file `f` that is a hardlink to a file outside the root
   **When** a peer publishes new content for `file:f`
   **Then** the outside file keeps its original content, and the mirror `f` holds the new content.

8. **Given** a mirror root detected as case-insensitive, already containing `A.txt` from key `file:A.txt`
   **When** a peer publishes `file:a.txt`
   **Then** it is materialized as `a (case conflict 1).txt`, a mapping row and a compatibility warning are recorded, and `GET /api/shares/{id}/compat` lists it with reason `CaseCollision`.

9. **Given** the alias `a (case conflict 1).txt` from criterion 8
   **When** the user edits it locally
   **Then** the watcher publishes the change under `file:a.txt`, and no new key for the alias name is created.

10. **Given** the alias `a (case conflict 1).txt` from criterion 8 already exists in the mirror
    **When** the sharer later adds a new file whose real name is exactly `a (case conflict 1).txt`
    **Then** no two keys ever claim one local name: the alias's local name contains a reserved PUA marker that a real source name cannot collide with by construction, so the new real name materializes under its own distinct local name, the pre-existing alias keeps its mapping and target, and both a mapping row and a `CaseCollision`/`AliasNameCollision` compatibility warning are recorded. If a source name ever does contain the reserved marker, that marker is escaped in turn, so the mapping remains injective.

11. **Given** a replica created before this story
    **When** the upgraded node starts
    **Then** the startup audit logs the number of v2-rejected keys per share, deletes nothing, and all previously replicated files remain in place.
