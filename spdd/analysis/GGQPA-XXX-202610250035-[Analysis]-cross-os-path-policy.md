# Analysis: Cross-OS peer path policy (share anything, forbid only cage escapes)

## Status

- State: Closed
- Readiness: Implemented as Story 71 (#186, closed) — the wire grammar, the producer encoder, the
  per-OS name policy, the name map and the handle-bound containment layer all shipped, so the
  record below is the design that produced them rather than a proposal. One rule was narrowed
  after the fact: non-UTF-8 names are refused at the grammar instead of carried, so §1.1's W-b is
  byte-based only over valid UTF-8.
- Superseded rule: non-UTF-8 acceptance. Owner decision 2026-11-15, shipped in PR #490
  (`a3b5009`), which closed #484 and its PR #487. The shipped rule is
  `specs/sync-reconciliation.md` DOC-KEY-002, enforced by `SafePathError::NonUtf8` in
  `packages/backend/src/sync/safe_path.rs`.
- Source: GGQPA-XXX placeholder (no JIRA ticket); the story is #186.

## Business Input

Source: owner instruction for the tracker task, which is binding.

- **Goal:** anyone, on any OS, can share any file or directory that their own OS allows.
  - A replica on a different OS materializes everything it safely can.
  - When a name cannot be represented locally, the user sees a warning and can accept it. It never becomes a hard block.
- **Hard prohibitions (the only ones):**
  - escaping the mirror root ("the cage"): path traversal, absolute or drive or UNC paths, and symlink, junction or reparse-point redirection out of the root;
  - anything else that is dangerous to _other_ peers.
- **Target platforms:**
  - Linux, Windows and macOS desktops.
  - Especially NAS: Synology, QNAP, TrueNAS and Unraid. These run ext4, btrfs or ZFS, use SMB and NFS exports, ACLs and case-insensitive shares, and contain metadata directories such as `@eaDir` and `#recycle`.
- **In scope:**
  - the wire format of `file:` doc keys;
  - key aliasing;
  - the per-OS mapping from the wire name to the local name;
  - the threat model of cage escapes per OS;
  - race-free containment;
  - warnings UX;
  - migration from the current parser.
- **Out of scope:**
  - content-level risks such as malicious `.lnk`, `desktop.ini`, `autorun.inf` or macro documents. These are not cage escapes; see Risks.
  - ACL and xattr replication.
- **Constraints:**
  - Existing replicas (two Linux hosts, both written by the local watcher) must keep working.
  - Production today is Linux-only: static musl binaries in Docker. There is no Windows or macOS CI target.

## Linked Work Items

- No GitHub issue — GGQPA-XXX placeholder. User Story 71 (`requirements/[User-story-71]cross-os-path-policy.md`, staged alongside this file).
- **Origin:**
  - SEC-003 (doc-key path traversal), fixed in PR #28.
  - Staged analysis `GGQPA-XXX-202610242330-[Analysis]-strict-canonical-peer-paths.md`. That analysis recommended a _strict allowlist_ grammar rejecting `\`, `:`, trailing dot or space and `CON`. **This analysis supersedes it.** The owner goal makes those names legal, so they must turn into warnings rather than rejections. Its aliasing and TOCTOU findings are reused.
- **Related:**
  - Story 92 trust-boundary contract TB-DOC-KEY (`requirements/[User-story-92]living-docs-conformance.md`).
  - Story 70 (three-peer scenario tests, PR #34). Its scenario harness is the natural place for the cross-peer tests.

## Project Fingerprint

- **Stack:** a Rust 2024 backend (`packages/backend`) on axum 0.8 and tokio. Replication uses iroh 1.0-rc, iroh-docs 0.99 and iroh-blobs 0.101. State lives in SQLite (rusqlite, bundled).
- **Filesystem input:** `notify` 8 plus `walkdir` (with `follow_links(false)`, `fs/watcher.rs:663`).
- **Entry points:**
  - the HTTP API (`handlers/`, `services/`);
  - background watcher tasks (`fs/watcher.rs`), which act as the local producer of doc keys;
  - doc-sync and apply (`sync/`), which act as the remote consumer.
- **Doc keys:** `file:<relative_path>` (`doc_keys.rs:3`). iroh-docs keys are **arbitrary bytes**. At the time of writing both ends treated them as UTF-8, lossily (see the surface table); the shipped grammar now refuses bytes that are not valid UTF-8, so neither end decodes a key it did not accept.
- **Tests:**
  - inline `#[cfg(test)]` modules with `tempfile`;
  - a `FileSystem` trait in `sync/apply.rs:46` for fault injection.
- **Dependencies:**
  - `libc` is already present.
  - `rustix`, `cap-std` and `unicode-normalization` are **not** dependencies (checked in `packages/backend/Cargo.toml`).

## Relevant Codebase Surface

| Concept                       | Location                                                                                 | Notes                                  |
| ----------------------------- | ---------------------------------------------------------------------------------------- | -------------------------------------- |
| Wire-path validator           | `sync/safe_path.rs` `SafeRelativePath::parse`                                            | See the validator row below.           |
| Containment                   | `sync/safe_path.rs` `SafeRoot` (`walk_parents`, `verify_target`, `prepare_write_target`) | See the containment row below.         |
| Consumer: apply               | `sync/apply.rs:127,163,194,239,243,300`                                                  | See the apply row below.               |
| Consumer: index rebuild       | `services/share_service.rs:240-270`                                                      | See the index-rebuild row below.       |
| Consumer: conflict resolution | `services/share_service.rs:1377-1391, 1440-1468`                                         | See the conflict-resolution row below. |
| Producer: watcher             | `fs/watcher.rs:169` `normalize_relative_path`                                            | See the watcher row below.             |
| Activity / conflicts          | `store/activity.rs` `ActivityEventKind`, `store/mirror_state.rs:355` `record_conflict`   | Existing surfaces for warnings.        |

**Validator (`SafeRelativePath::parse`):**

- **Rejects:**
  - empty input;
  - NUL, `\` and `:`;
  - a leading `/`;
  - `..`;
  - paths over 4096 bytes and segments over 255 bytes.
- **Silently normalizes** `//`, `.` and a trailing `/`.

**Containment (`SafeRoot`):**

- It is a check-then-use path walk built on `symlink_metadata` and `canonicalize`.
- Symlinks are tolerated if they resolve inside the root.

**Consumer: apply (`sync/apply.rs`):**

- It parses each path, runs the `SafeRoot` check and then calls plain `std::fs::write` or `std::fs::rename` **by path** (`apply.rs:60-69`).
- `std::fs::write` truncates in place.

**Consumer: index rebuild (`share_service.rs:240-270`):**

- It decodes the key with `String::from_utf8_lossy` (line 240), so non-UTF-8 keys alias through U+FFFD.
- A parse failure produces a warning and a `record_conflict`.
- **Resolved** (2026-11-15, PR #490): the canonical grammar rejects non-UTF-8 bytes before any
  decode (`SafePathError::NonUtf8`), so no key reaches a lossy conversion on this path. What
  remains is display-only — `SafeRelativePath::to_display()` and the truncated conflict detail —
  and neither is fed back into key or path construction.

**Consumer: conflict resolution (`share_service.rs:1377-1391`, `1440-1468`):**

- `SafeRoot` checks are followed by `tokio::fs::create_dir_all` plus `tokio::fs::write`, by path.

**Producer: watcher (`fs/watcher.rs:169` `normalize_relative_path`):**

- It computes `strip_prefix(root)`, then `to_string_lossy()`, then `.replace('\\', "/")`.

### Defects found while mapping the surface (verified by reading the code)

All seven are closed by the shipped implementation; each entry records the defect as it stood and
the mechanism that closed it.

- **D1. The producer aliases backslashes.**
  - On Linux, the legal file name `a\b` is emitted as key `file:a/b`, which is a different, nested path.
  - Two local files, `a\b` and `a/b`, collapse to one key and silently overwrite each other on peers.
  - Rejecting `\` on the consumer did not catch this, because the producer had already rewritten it.
  - **Resolved:** `wire_path_from_local` carries name bytes verbatim — no backslash rewriting — and
    `\` is an ordinary byte inside a segment.
- **D2. The producer is lossy for non-UTF-8 names.**
  - `to_string_lossy` maps every invalid byte to U+FFFD, so two distinct Linux files can produce one key.
  - The receiver then writes a file whose name differs from the original.
  - **Resolved by refusal, not by encoding** (2026-11-15, PR #490): `wire_path_from_local`
    returns `None` for a name that is not valid UTF-8, so the watcher publishes nothing and
    reports the skip. No key is produced, so nothing can alias.
- **D3. The consumer is lossy for non-UTF-8 keys.**
  - `from_utf8_lossy` in the index rebuild has the same aliasing on the receiving side, for keys crafted by a peer.
  - **Resolved by refusal** (2026-11-15, PR #490): `SafeRelativePath::parse` rejects the bytes
    with `SafePathError::NonUtf8` before any decode, so a crafted key becomes a conflict row and
    never a filesystem write.
- **D4. Normalization aliasing.**
  - `a/b`, `a//b`, `./a/b` and `a/b/` are distinct doc keys that resolve to one local file (from the previous analysis, still present).
  - **Resolved:** the grammar is canonical-only — `parse` is the identity on success and rejects
    a non-canonical payload instead of normalizing it (`SafePathError::EmptySegment`,
    `CurrentDir`), so four spellings can no longer reach one file.
- **D5. Producer and consumer disagree on the grammar.**
  - The watcher emits `a:b` (legal on Linux and macOS), and every consumer rejects it as `Colon`.
  - Today, therefore, **a Linux user sharing `meeting 10:30.txt` silently fails to replicate it.** A conflict row is recorded on the receiver, but nothing is shown to the sharer.
  - This directly violates the owner goal.
  - **Resolved:** `:` is legal on the wire; the consumer maps it per OS at materialization time
    (`ForbiddenChar` on Windows-style targets, verbatim on POSIX). The grammar and the producer
    now share one contract, enforced by
    `sync::safe_path::tests::accepts_names_that_any_os_legitimately_allows` and
    `sync::apply::tests::awkward_but_legal_names_materialize_verbatim`.
- **D6. Hardlink write-through.**
  - `std::fs::write` opens and truncates an existing file in place.
  - If the mirror root contains a hardlink to a file outside the root (planted locally, or present on a NAS share), a peer update overwrites the outside file.
  - The `SafeRoot` checks only look at symlinks.
  - The attacker needs local write access to the mirror, so this is a local-capability escalation and not remote-only. It still falls inside "redirection out of the root".
  - **Resolved:** every write creates a fresh inode in a temp file and renames it into place, so
    a hardlinked outside file keeps its content (DOC-KEY-007). Enforcing tests:
    `sync::safe_root::tests::hardlinked_outside_files_are_never_written_through`,
    `sync::apply::tests::hardlinks_to_outside_files_are_not_written_through`.
- **D7. TOCTOU.**
  - Between `prepare_write_target` and the by-path write, a local process can swap a checked directory for a symlink (from the previous analysis).
  - **Resolved:** containment is handle-bound — every create, write, rename and delete resolves
    relative to open directory handles (`openat2(RESOLVE_IN_ROOT | RESOLVE_NO_SYMLINKS)`, with an
    `openat(O_NOFOLLOW)` walk as the fallback), so there is no check-then-use window
    (DOC-KEY-006). Enforcing test:
    `sync::apply::tests::symlink_race_cannot_redirect_writes_outside_the_root`.

## Domain Concepts

### Reuse

- `SafeRelativePath` remains the single type for "a wire path that passed validation". `SafeRoot` remains the single containment API, and its implementation changes.
- `record_conflict` and `ActivityEventKind` remain the surfaces for per-file problems.
- The `FileSystem` trait (`apply.rs:46`) remains the seam for testing the new materializer.

### Extend

- **`SafeRelativePath`.**
  - It becomes byte-based: it wraps a `Vec<u8>`/`Bytes` and exposes `as_bytes()`, plus `to_display()` for logs and UI.
  - It follows a _minimal_ wire grammar and is **canonical-only**: no normalization, so a non-canonical input is rejected.
- **`SafeRoot`.**
  - It holds an open directory handle (a `cap_std::fs::Dir`) instead of a canonical `PathBuf`.
  - All writes, renames, deletes and mkdirs go through it.
- **The watcher's `normalize_relative_path`.**
  - It becomes `wire_path_from_local`. This is a lossless OS-specific encoder: Unix `OsStr` bytes, or Windows UTF-16 to UTF-8 (with a WTF-8 fallback for unpaired surrogates).
  - It consults the name-mapping table so that locally aliased names round-trip back to their original wire key.

### Introduce

- **Wire path grammar (TB-DOC-KEY v2).**
  - It is an OS-independent definition of what can ever appear after `file:`.
  - It is justified because today the grammar is implicit and split between the producer and the consumer (D1 and D5).
- **`LocalNamePolicy`, one per OS and per filesystem.**
  - It decides, for each segment of a wire path, whether it can be materialized as-is on _this_ receiver.
  - If it cannot, the policy yields a reversible local alias and a `CompatWarning`.
  - This is justified because the question "can this OS store it?" is distinct from "is this dangerous for everyone?", and today the two are conflated in one function.
- **Name-mapping table.**
  - A new `mirror_state` SQLite table: `share_id, wire_path BLOB, local_path TEXT/BLOB, reason`.
  - It records every non-identity materialization. The table is the source of truth for:
    - reverse mapping in the watcher, so that a local event on an alias is emitted under the original wire key;
    - collision bookkeeping for case and Unicode collisions.
  - It is justified because no existing store records the local name ↔ key relationship. Without it, a mapped name would echo back to peers as a new file.
- **`CompatWarning`.**
  - A typed reason, shipped as `NameMappingReason` (`packages/backend/src/sync/name_policy.rs`):
    `ReservedMarker`, `ReservedName`, `ForbiddenChar`, `TrailingDotOrSpace`, `CaseCollision`,
    `NormalizationCollision`, `AliasNameCollision`, `ContainmentRefused`, `UnrepresentableName`.
  - Length is not a reason code: a wire-bound overflow is refused by the grammar as
    `SafePathError::TooLong`, and a filesystem refusal after mapping (`ENAMETOOLONG`) is
    `UnrepresentableName`.
  - It surfaces as activity events and as a per-share "compatibility" list.

### Business rules (invariants)

- **R1. Bijection on the wire.** One wire path corresponds to exactly one canonical byte string. Any input that is not canonical is rejected, never repaired. This removes D4.
- **R2. Cage rules are OS-independent and hard.** Every receiver rejects the same set of wire paths, regardless of its OS:
  - empty paths or empty segments;
  - `.` or `..` segments;
  - a leading `/`;
  - NUL;
  - length overflow.
- **R3. Compatibility rules are OS-specific and soft.** A wire name that the local OS cannot store as-is is mapped to a local alias, recorded in the mapping table, and warned about. It is never passed raw to an OS API that would reinterpret it, such as `:` to NTFS, `\` to Win32, or a trailing dot to Win32.
- **R4. Producers never rewrite names.** The watcher emits exactly the local name, losslessly encoded, or the original wire key for a known alias. It never substitutes `\` with `/` or invalid bytes with U+FFFD.
- **R5. Materialization never follows a link out of the root.** It also never writes through a hardlink with `nlink > 1`; it writes a new inode via a temp file plus rename.
- **R6. A warning is never a block for the sharer.** The sharer can always share. Warnings are informational for the sharer and actionable for the receiver: accept the alias, rename at the source, or exclude.

## 1. Wire format vs local name

### 1.1 Candidate wire encodings

| Option                                          | Description                                                                                                                                                                                         | Pros                                                                   | Cons                                                                                                                                                                                  |
| ----------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **W-a: UTF-8 only**                             | The segment must be valid UTF-8.                                                                                                                                                                    | Simple, human-readable keys; every OS can display them.                | Linux names that are not UTF-8 (legacy Latin-1 trees, common on old NAS shares) cannot be shared. That violates "share anything the OS allows" unless the producer escapes them.      |
| **W-b: raw bytes**                              | The segment is any bytes except `/` and NUL. **Scope narrowed 2026-11-15 by the owner decision in PR #490: valid UTF-8 only — `\`, `:` and control characters stay legal, non-UTF-8 bytes do not.** | Lossless for Linux, which is the native model for ext4, btrfs and ZFS. | Windows and macOS receivers must decode the bytes. Keys may not be printable. Every consumer must stop using `String`. The non-UTF-8 half of this column is moot after the narrowing. |
| **W-c: UTF-8 plus an escape for invalid bytes** | For example, percent-encode or use a PEP 383 style escape for bytes that are invalid UTF-8.                                                                                                         | Printable, lossless and still a `String`.                              | An escaping layer on the wire creates its _own_ aliasing problem: a literal `%41` versus an escaped one. It needs an escape for the escape character, and it is easy to get wrong.    |

- **Recommendation: W-b with a UTF-8 expectation — narrowed by the owner on 2026-11-15 (PR #490).**
  - On the wire, a segment is bytes, so the grammar is byte-based.
  - Producers emit UTF-8 whenever the local name is UTF-8, which is the case for all Windows and macOS names and nearly all Linux names.
  - **The narrowing turned the expectation into the rule.** A name that is not valid UTF-8 has
    no wire form at all: the producer does not publish it and the grammar refuses such a key.
    Such a name can only be created on a byte-name filesystem (APFS accepts only valid UTF-8,
    NTFS stores UTF-16), and both surfaces that address a path here are UTF-8 — the JSON API's
    `relativePath` and the text `.kinhive-select` — so replicating one would produce a file no
    client could select, free, restore or resolve.
  - iroh-docs keys are already bytes, so this costs nothing on the wire. The cost falls on the consumer code: replace `from_utf8_lossy` (D3) with a byte path type.
  - Display uses lossy UTF-8 for logs and UI only (`SafeRelativePath::to_display`), never for key
    or path construction. There is no warning to attach to such a name: nothing is accepted, so
    there is nothing to warn about.
- **Windows producers** encode UTF-16 as UTF-8. Unpaired surrogates, which NTFS allows, use WTF-8 so they round-trip. This is how Rust's `OsStr` on Windows behaves internally (verified via std docs: `OsStrExt::encode_wide`/WTF-8 is the documented internal representation; exposing it requires `os_str_bytes`-style handling — **to verify** which stable API to use).

### 1.2 Separators

- `/` is the only separator on the wire. `\` is an ordinary byte inside a segment.
- This makes Linux `a\b` shareable (fixing D1). A Windows producer can never emit `\` inside a segment, because Windows cannot create such a name.

### 1.3 Unicode normalization (NFC vs NFD)

- **Linux** (ext4, btrfs, ZFS without `normalization=`) treats NFC and NFD as distinct names. Both can coexist, so both are legitimate distinct wire paths. **Normalizing on the wire would alias them, which violates R1.**
- **macOS:**
  - **APFS** preserves the bytes it is given but looks names up normalization-insensitively.
  - **HFS+** stores names as (a variant of) NFD.
  - A macOS producer therefore emits whatever form is stored. On HFS+ that is NFD even if the user typed NFC.
- **ZFS** has a `normalization=formD|formC` dataset property. TrueNAS SMB-share presets **may** set it. This is unverified; check on a real TrueNAS install.

**Decision:**

- Do **not** normalize on the wire.
- Receivers whose filesystem is normalization-insensitive (macOS, possibly ZFS with `normalization`) detect `NormalizationCollision` locally, using an NFC-folded lookup over the siblings in the same directory, and alias the second name (§1.5).
- The macOS echo problem: a peer sends NFC `é.txt`, HFS+ stores NFD, and the watcher sees NFD.
  - The name-mapping table records `wire=NFC → local=NFD`.
  - The watcher's reverse lookup emits the original NFC key, so nothing echoes.
- **Prior art:**
  - Syncthing normalizes to NFC internally and, on macOS, converts NFD names. Its folder option `autoNormalize` (default on) renames non-NFC local files to NFC, and it warns otherwise.
    - Source: Syncthing config docs, folder `autoNormalize` (https://docs.syncthing.net/users/config.html). The precise behavior was recalled from the docs and **not re-read in this run**.
    - The Syncthing approach _renames user files_, which conflicts with "share anything" on Linux, where NFC and NFD may be distinct. We deliberately diverge from it.
- **Dependency:** `unicode-normalization`, which is small and widely used, is needed only for collision detection on receivers and not on the wire path.

### 1.4 Per-OS unrepresentable names and the reversible mapping

| Wire segment                                                                           | Linux                       | macOS                                           | Windows / NTFS / exFAT / SMB to a Windows server            | Mapping on an incapable receiver                                                                                                                                                                                                                                                                                                                       |
| -------------------------------------------------------------------------------------- | --------------------------- | ----------------------------------------------- | ----------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `a:b`                                                                                  | OK                          | OK, though Finder shows `/` and `:` swapped     | **Unsafe.** It opens NTFS ADS `a`, stream `b`.              | `a\u{F03A}b` (PUA)                                                                                                                                                                                                                                                                                                                                     |
| `a\b`                                                                                  | OK                          | OK                                              | **Unsafe.** It is a separator.                              | `a\u{F05C}b`                                                                                                                                                                                                                                                                                                                                           |
| `*?"<>\|`                                                                              | OK                          | OK                                              | Invalid                                                     | `U+F000 + byte` (see note on the Cygwin/WSL scheme below)                                                                                                                                                                                                                                                                                              |
| Control characters 0x01-0x1F                                                           | OK                          | OK                                              | Invalid                                                     | `U+F000 + byte`                                                                                                                                                                                                                                                                                                                                        |
| A trailing `.` or ` `                                                                  | OK                          | OK                                              | Silently stripped by Win32, which **aliases** `a.` with `a` | The last char is mapped to `U+F02E` / `U+F020`                                                                                                                                                                                                                                                                                                         |
| `CON`, `PRN`, `AUX`, `NUL`, `COM1-9`, `LPT1-9`, also with any extension, also `COM¹²³` | OK                          | OK                                              | A device name. Writing it opens the device.                 | The first char is mapped to its PUA form; see the open question on the encoding below                                                                                                                                                                                                                                                                  |
| Case-variant siblings (`A.txt`, `a.txt`)                                               | OK                          | Collides on case-insensitive APFS (the default) | Collides                                                    | Alias the second one: `a (case conflict 1).txt` plus a table row                                                                                                                                                                                                                                                                                       |
| NFC/NFD-variant siblings                                                               | OK                          | Collides                                        | OK on NTFS, which is not normalization-insensitive          | Alias as above                                                                                                                                                                                                                                                                                                                                         |
| Path longer than 260 UTF-16 units                                                      | OK up to PATH_MAX 4096      | OK up to 1024                                   | Fails without the `\\?\` prefix or `LongPathsEnabled`       | Use `\\?\`-prefixed APIs internally. Rust std handles this for absolute paths (to verify for our call sites). If it still fails, record it as not materialized with reason `UnrepresentableName`.                                                                                                                                                      |
| Segment longer than 255 bytes, or 255 UTF-16 units                                     | ext4 has a 255-_byte_ limit | 255 UTF-16 units                                | 255 UTF-16 units                                            | The grammar refuses it as `SafePathError::TooLong` before materialization. Note: a 255-UTF-16-unit Windows name can be up to 765 UTF-8 bytes, so **the current wire limit of 255 bytes per segment rejects legal Windows and macOS names.** The wire limit must be raised to 1020 bytes per segment and the total to 16 KiB or so; see Open Questions. |
| Non-UTF-8 bytes                                                                        | Refused at the wire         | Refused at the wire                             | Refused at the wire                                         | Not a per-OS mapping at all: the grammar rejects the bytes with `SafePathError::NonUtf8` (2026-11-15, PR #490), so no receiver ever sees them and the per-OS columns are moot.                                                                                                                                                                         |

**PUA mapping prior art:**

- Cygwin maps characters that are illegal on Windows to `U+F000 + ch`.
- WSL (DrvFs) does the same for reserved characters.
- Samba `vfs_catia` and macOS SMB (SFM) use comparable PUA ranges. The SFM range is `U+F001-U+F029`, so it is _not_ identical.
- Sources:
  - StackOverflow summary: https://stackoverflow.com/questions/76738031/unicode-private-use-characters-in-ntfs-filenames
  - Cygwin user guide "Pathnames / Special characters in filenames" (https://cygwin.com/cygwin-ug-net/using-specialnames.html). **Not re-read in this run.**
  - Syncthing proposal #9539 "Sync reserved characters" proposes the same idea and is still an open proposal: https://github.com/syncthing/syncthing/issues/9539
- **Benefit:** choosing `U+F000 + byte` makes our aliases **interoperate with WSL, Cygwin and Samba-catia** users opening the same tree.
- **Ambiguity:**
  - A real file name that already contains a character in U+F000-U+F0FF, mapped back, would collide with an escape.
  - Resolution: the mapping table is authoritative, and reverse mapping is applied **only** to paths that have a table row. A name with a literal PUA character and no row is passed through unchanged.
  - This is the key reason the table exists, instead of a purely stateless encoding.

**Prior art for the alternatives:**

- **Dropbox "flexible file names"** replaces with `_` locally. It is lossy, can collide, and is opt-in with a notification. Source: https://help.dropbox.com/sync/flexible-filenames.
  - The upside of `_`: it is readable in Explorer.
  - The downside: it is not reversible without a table, and `a:b` and `a_b` collide.
  - We prefer PUA plus the table. The UI can still _display_ the original name.
- **Dropbox case conflicts** append ` (Case Conflict)`. Source: https://help.dropbox.com/organize/case-conflict. Our case-collision alias follows the same pattern.
- **Syncthing:**
  - On Windows it refuses invalid names (a per-file "invalid filename" error that keeps retrying): https://forum.syncthing.net/t/invalid-name-problem/17396 and https://forum.syncthing.net/t/ignore-pattern-for-windows-reserved-characters/19027.
  - `caseSensitiveFS=false` (the default) enables case-conflict _detection_, and conflicting files are not synced: https://docs.syncthing.net/advanced/folder-caseSensitiveFS.html.
  - Syncthing is therefore _blocking_, which is exactly the UX the owner rejects.
- **Nextcloud:**
  - The server supports any POSIX name.
  - Since server version 30 (approximately; **to verify**), admins can enforce "Windows compatible filenames" server-side: https://docs.nextcloud.com/server/stable/admin_manual/configuration_files/windows_compatible_filenames.html.
  - The desktop client shows a notification and skips the file. Users report it as easy to miss: https://github.com/nextcloud/server/issues/38614.
  - Lesson: warnings must be persistent and listable, not transient toasts.
- **git:** `core.protectNTFS` and `core.protectHFS` (CVE-2014-9390).
  - The case of `.git` versus `.GIT`, `git~1` (an 8.3 short name), `.git.` and `.git ` (trailing dot or space), and HFS+ ignorable code points (`.g\u200Cit`) let a malicious tree overwrite repository metadata on Windows and macOS.
  - `protectNTFS` has been on by default everywhere since git 2.24.1.
  - Sources: https://github.com/git/git/blob/master/Documentation/config/core.adoc and https://github.com/git/git/commit/9102f958ee5254b10c0be72672aa3305bf4f4704.
  - **Lesson for us:** OS-level name aliasing (case, 8.3, trailing dot or space, ignorable code points) turns into a _security_ bug as soon as a name is privileged. In Kinhive, nothing inside the mirror root is privileged: the app state lives outside the root. So these aliasings are _integrity_ issues (one file overwrites another), not cage escapes, **as long as no app state is ever stored inside a mirror root.** That becomes invariant R7.
- **rsync** transfers raw bytes, with optional `--iconv` charset conversion. It has no cross-OS name mapping, and on Windows (cygwin rsync) it inherits the Cygwin PUA mapping. Source: rsync(1) man page, `--iconv` (**not re-read in this run**).
- **Resilio Sync:** we found no authoritative public documentation of its invalid-name handling in this run. **Unverified, omitted.**

### 1.5 Collision aliases (case, normalization)

- When materializing into a directory on a case-insensitive or normalization-insensitive filesystem, the receiver checks for an existing sibling that is _equal under folding_ but has different wire bytes.
- If one exists, the newcomer is materialized as `<stem> (case conflict N)<ext>` and a table row with reason `CaseCollision` or `NormalizationCollision` is written. The first writer keeps the plain name.
- **Detecting whether a filesystem is case-insensitive.**
  - The OS alone is a bad guess:
    - SMB shares from Linux NAS are often case-insensitive;
    - ZFS can be set with `casesensitivity=insensitive`;
    - ext4 can be case-folded per directory with `+F`, and Android and Steam Deck do use this.
  - Recommended approach: **probe per mirror root.** Create `.bl-probe-<rand>`, stat `.BL-PROBE-<RAND>`, and delete the probe. Do the same for NFC/NFD.
  - Cache the result for each root and re-probe at startup.
  - Syncthing uses a similar runtime approach; see its wiki https://github.com/syncthing/syncthing/wiki/Filesystem-Case-Sensitivity (not re-read).
  - Per-directory case-folding (ext4 `+F`, Windows per-directory case sensitivity via `fsutil`) makes even a per-root probe imperfect. The fallback: treat an `AlreadyExists` or an unexpected "existing file has different bytes" result at create time as a collision. This means a defensive `O_EXCL`-style create, which cap-std supports via `OpenOptions::create_new`.

## 2. Key aliasing

- **Decision: reject non-canonical keys on the wire (no dedupe).**
  - **Canonical** means: non-empty segments joined by single `/`, no leading or trailing `/`, no `.` or `..` segment, no NUL, within the length bounds.
  - `parse(x)` returns `Ok` only when `x` is already canonical (identity on success).
- **Why not dedupe:**
  - Dedupe would need a policy for which of `a//b` and `a/b` wins, and that state must be consistent on every peer, so it effectively becomes a protocol.
  - Rejecting is local, stateless and identical everywhere.
- **Does it block legitimate names?**
  - No. A canonical form exists for every real file, and the producer (fixed per R4) always emits it.
  - Only crafted or buggy keys are rejected. They are logged, recorded as a conflict row (as today), and counted in a per-share "rejected keys" counter that the UI can show.
- **Legacy data:**
  - Both current replicas were written by the watcher, which never emits `//`, `./` or a trailing `/` (strip_prefix output).
  - Legacy keys that will now be **accepted** (`a:b` and similar) were previously rejected and skipped. They start replicating after the upgrade, which is the desired effect.
- **OS-level aliases are deliberately _not_ wire aliases.**
  - `a.` and `a`, `A` and `a`, and NFC and NFD are distinct on the wire.
  - They become distinct local files through the alias mechanism (§1.4, §1.5). They never become one file.

## 3. Cage-escape threat model per OS

The model has two layers.

- **The wire layer (OS-independent, hard reject):** it rejects anything that is a traversal or an absolute path _in the generic `/` model_.
- **The materialization layer (OS-specific, never hard reject except for genuine escapes):** it guarantees that the bytes handed to the OS cannot be _reinterpreted_ by that OS as anything other than "one plain component, under this directory handle".

| Vector                                                                              | OS                                          | Layer           | Handling                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| ----------------------------------------------------------------------------------- | ------------------------------------------- | --------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `..` segment                                                                        | all                                         | wire            | Reject (R2).                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| Leading `/`                                                                         | all                                         | wire            | Reject.                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| NUL                                                                                 | all                                         | wire            | Reject (C APIs truncate at NUL).                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| `C:foo`, `C:\x`, `\\server\share`, `\\?\C:\`, `\\.\PhysicalDrive0`                  | Windows                                     | materialization | On the wire these are legal single segments, because `\` and `:` are ordinary bytes. On Windows, `:` and `\` are **always PUA-mapped before reaching any Win32 or NT API**, so a drive, UNC or device prefix cannot form. They are not rejected, which keeps the owner goal: a Linux user may have a file literally named `C:foo`.                                                                                                                                            |
| NTFS ADS `file:stream`, `file::$DATA`                                               | Windows                                     | materialization | `:` is mapped, so no ADS can be addressed.                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| Trailing dot or space (`a.` aliasing `a`; `.. ` aliasing `..`!)                     | Windows                                     | materialization | Mapped (`U+F02E`/`U+F020`). Note that `.. ` and `... ` are **traversal on Win32**, because the trailing dots and spaces are stripped to `..`. The mapping neutralises this; it is the most important Windows rule.                                                                                                                                                                                                                                                            |
| DOS device names (`CON`, `NUL.txt`, `COM1`, `CONIN$`, `CONOUT$`)                    | Windows                                     | materialization | Mapped, so writes to devices are impossible.                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| 8.3 short names (`PROGRA~1`)                                                        | Windows                                     | materialization | A wire name `FOO~1` may alias an existing long name on volumes with 8.3 generation. Inside the root this is an integrity issue, not an escape. Mitigation: before creating `X~N` names on such volumes, check that an existing sibling's short name does not equal X~N. If one does, alias with a conflict suffix. cap-std rejects nothing here; the check is ours (**to verify** whether `GetShortPathNameW` is needed or whether `FILE_ID` comparison after open suffices). |
| Junctions, reparse points, symlinks inside the root                                 | Windows                                     | materialization | Open every component with `FILE_FLAG_OPEN_REPARSE_POINT` and refuse to traverse reparse points. cap-std's Windows backend does this per component (to verify that its flag usage covers junctions and not only symlinks).                                                                                                                                                                                                                                                     |
| Symlinks inside the root pointing out                                               | Linux, macOS                                | materialization | `openat2(RESOLVE_BENEATH)` on Linux, or cap-std's manual per-component resolution elsewhere.                                                                                                                                                                                                                                                                                                                                                                                  |
| Symlinks inside the root pointing inside                                            | all                                         | materialization | **Decided (owner, 2026-11-12): do not follow any symlink during materialization** (`RESOLVE_NO_SYMLINKS`); an existing symlink at a target or parent is a conflict and warns. Not a containment call — the cage holds either way under DOC-KEY-007 — but a path-keyed mirror cannot carry two keys for one inode. Rationale and consequences: Open Questions 1.                                                                                                               |
| Hardlinks to outside files (D6)                                                     | Linux, macOS, NTFS                          | materialization | Always write through a temp file in the same directory, `fsync`, and then `renameat` over the target, so the hardlinked inode is never modified. For deletes, an `unlinkat` of the link is harmless.                                                                                                                                                                                                                                                                          |
| Case or Unicode folding making `A/x` land in an existing `a/`                       | macOS, Windows, case-insensitive SMB or ZFS | materialization | This is not an escape, because both are inside the root. It is handled as a collision alias. **R7** (no app state inside the mirror root) keeps this harmless.                                                                                                                                                                                                                                                                                                                |
| HFS+ ignorable code points (U+200C etc.)                                            | macOS                                       | materialization | Same as above: integrity, not an escape, under R7.                                                                                                                                                                                                                                                                                                                                                                                                                            |
| TOCTOU (directory swapped for a symlink between check and use, D7)                  | all                                         | materialization | Eliminated by handle-relative operations (§4).                                                                                                                                                                                                                                                                                                                                                                                                                                |
| Mount points or bind mounts inside the root                                         | Linux, NAS                                  | materialization | Crossing into another mount is not an escape _of the path namespace_, but it may surprise users, for example Docker volumes nested in the root. Optional `RESOLVE_NO_XDEV`; see Open Questions.                                                                                                                                                                                                                                                                               |
| `@eaDir`, `#recycle`, `#snapshot`, `.DS_Store`, `Thumbs.db`, `desktop.ini`, `.zfs/` | NAS, desktops                               | producer and UX | These are not cage issues. Default producer-side ignore suggestions are shown at share creation, as a warning with one-click "exclude" (§5). On the **receiver**, writing into `.zfs/` or `#snapshot` would fail with read-only errors, which become warnings.                                                                                                                                                                                                                |
| Very long or deeply nested paths (resource exhaustion)                              | all                                         | wire            | Wire bounds (total bytes, segment bytes, depth). A depth limit is new; propose 256.                                                                                                                                                                                                                                                                                                                                                                                           |

- **"Dangerous to other peers"** means only: making a peer write outside its root, or making it address a device or stream. Every such vector is either a wire reject (`..`, `/`, NUL) or neutralised by mandatory mapping on the OS where it is meaningful (`:`, `\`, trailing dot or space, device names).
- **No legitimate name on any OS is hard-rejected.** A Windows user can create none of the rejected forms; a Linux or macOS user can create none of `..`, `/`-in-name or NUL.

## 4. Race-free containment

### Options

- **`openat2(2)` with `RESOLVE_BENEATH | RESOLVE_NO_SYMLINKS` (Linux 5.6+).**
  - The kernel guarantees that resolution never leaves the directory fd and never follows symlinks.
  - With `RESOLVE_NO_MAGICLINKS` it also blocks `/proc` magic links.
  - Atomic, one syscall, no TOCTOU. Available via `rustix::fs::openat2` and `libc::syscall`.
  - Linux-only. Docker's default seccomp profile allows `openat2` since Docker 20.10.x and moby #42320. Older runtimes return `ENOSYS`/`EPERM`, which **needs a fallback** (to verify on mikr.us hosts: `uname -r` and the Docker version).
- **`cap-std` (Bytecode Alliance; `Dir` = a capability to a directory).**
  - The API mirrors `std::fs`, but every operation is relative to a `Dir`.
  - **On Linux** it uses `openat2(RESOLVE_BENEATH)` when available and falls back to a manual component-by-component `openat(O_NOFOLLOW)` resolver. It handles `ENOSYS` (source: https://github.com/sunfishcode/cap-std README and issue #423).
  - **On macOS** it uses manual per-component resolution with `O_NOFOLLOW`. Newer macOS has `O_RESOLVE_BENEATH` (https://danielcosenza.com/posts/mac-openat-path-confinement-beneath-no-follow/), and **whether cap-std uses it is unverified**.
  - **On Windows** it emulates the same by opening each component relative to a handle (`NtCreateFile` with a root directory, via `cap-primitives`/`winx`), refusing reparse-point escapes. There is no native RESOLVE_BENEATH on Windows (https://stackoverflow.com/questions/71893933).
  - Dependency cost: `cap-std` → `cap-primitives`, `rustix`, `io-lifetimes`, `ambient-authority`, plus `winx` and `windows-sys` on Windows. These are mature (used by wasmtime and WASI). Binary size impact is estimated at a few hundred KB (**unmeasured**).
- **`rustix` alone.** It gives `openat`/`openat2`/`renameat`/`unlinkat`/`mkdirat` on Unix only. We would hand-write the fallback resolver and the Windows path. That is not worth it when cap-std already exists.
- **Status quo** (check-then-use on paths): racy (D7), and it ignores hardlinks (D6).

### Behavior on NAS and remote filesystems

- **ext4, btrfs and ZFS (local on the NAS):** full support. ZFS `.zfs/snapshot` is read-only; writes fail with `EROFS`, which becomes a warning.
- **NFS mounts** (a Linux client writing to an NFS-mounted mirror):
  - `openat2` works on the client side; resolution is client-side per component.
  - Rename atomicity holds within one directory on NFSv3 and v4.
  - Symlink containment is enforced client-side and is therefore reliable for _our_ writes.
  - Server-side races by other NFS clients are outside our control. This is the same for any tool.
- **SMB/CIFS mounts** (`cifs.ko` on Linux, a Windows mapped drive, a macOS smbfs):
  - Symlinks may appear as reparse points (Windows) or `mfsymlinks` (Linux cifs).
  - Case-insensitivity is typical, so the probe (§1.5) is required.
  - Characters illegal on the _server_ (a Windows server) are rejected by the server even if the client OS is Linux. The materializer must also treat `EINVAL`/`ENOENT` on create as "unrepresentable here", mapping and retrying once, and then warning. **The OS is not a reliable predictor of name capability; the target filesystem is.** This is a strong argument for probing plus error-driven fallback.
- **Docker:**
  - The mirror root is a bind mount or volume. Containment is relative to the container's view. `RESOLVE_NO_XDEV` would _break_ setups where sub-directories are separate mounts, so it should not be default-on.

### Performance

- `openat2` is one syscall per open.
- The cap-std manual fallback adds one `openat` per component, which is comparable to the current `walk_parents` (one `symlink_metadata` per component plus `canonicalize`, itself O(components) syscalls). It is a net neutral-to-better path.
- Temp file plus rename adds one `rename` and an optional `fsync` per write. `fsync` on NAS HDD arrays is the main cost. Make it a per-share setting, defaulting on for correctness.

### Recommendation

- Adopt **`cap-std`** for all mirror writes (`Dir::open_ambient_dir(root)` once per apply batch).
- The temp-plus-rename write implements R5.
- Use `rustix` directly only if something cap-std does not expose is needed, such as `RESOLVE_NO_XDEV` or a `statx` mount id.
- Keep `SafeRoot` as the public name and swap its internals, so callers in `apply.rs` and `share_service.rs` change from `std::fs::*(path)` to `root.write(rel, bytes)` and similar.
- Remove `walk_parents`/`canonicalize`-based checks once covered.

## 5. Warnings UX

- **Where warnings surface:**
  1. **Share creation (sharer side).** The initial scan computes a _portability report_ against all target profiles (Windows, macOS, case-insensitive SMB) without blocking. The report lists:
     - names that will be aliased on Windows or macOS;
     - case and normalization groups;
     - paths over 260 characters;
     - NAS metadata dirs (`@eaDir`, `#recycle`, `.DS_Store`, `Thumbs.db`), with one-click "exclude".
       Action: "Share anyway" (default), with optional rename suggestions. Nothing is blocked.
  2. **Ongoing (sharer side).** New incompatible names produce a low-severity activity event `PortabilityWarning`, rate-limited and aggregated per directory.
  3. **Joiner side, at materialization.**
     - Each alias creates an activity event `MaterializedWithAlias { wire, local, reason }` and a row in a per-share **"Compatibility"** list. The list is persistent (fixing Nextcloud's missed-toast problem) and shows the original name, the local name and the reason.
     - Unmaterializable entries appear as `NameNotMaterialized { wire, reason }` in the same
       list, with `reason` one of `ContainmentRefused` or `UnrepresentableName`; a wire-bound
       overflow never reaches this list because the grammar refuses it first. The data stays in the doc and blob store, so another replica can still get it, and the file can be downloaded via the UI or API.
  4. **Joiner side, at join time.** Before the first sync, the join pipeline (`handlers/join_pipeline.rs`) shows a summary such as "N files will be stored under different local names on this system", based on the probe and the manifest.
- **Accepting risk:**
  - Accepting per share ("accept aliases for this share") hides the per-file events. The list stays available.
  - The alternative per entry is "exclude locally": a local-only ignore that is never sent upstream.
  - Hard rejects (cage) are never acceptable. They appear as `RejectedUnsafeKey` with the raw key shown escaped, and they reuse the existing `record_conflict` path.
- **API shape:**
  - `GET /api/shares/{id}/compat` returns the list.
  - `CompatWarning` is serialized with stable reason codes so the web UI can localize it.
  - The UI work goes into its own child story (out of scope for 71; see the story).

## Strategic Approach

### Candidate A: Minimal fix: relax the parser, keep path-based I/O

- **Changes:**
  - Allow `\` and `:` in `parse`.
  - Add the per-OS mapping in `apply.rs` only.
  - Fix the producer (D1, D2).
- **Pros:** small (S/M); it fixes D5 for Linux↔Linux immediately.
- **Cons:**
  - D6 and D7 remain.
  - Without a mapping table, Windows and macOS aliases echo back as new files.
  - Non-canonical aliasing (D4) remains unless it is also addressed.
  - It is a partial step toward Candidate B and would be rewritten.
- **Effort:** S–M.

### Candidate B (recommended): Two-layer policy with handle-based materialization

- **Changes:**
  1. Wire grammar v2: bytes, canonical-only, minimal hard rules (R1, R2), raised segment and total limits, a depth limit. `SafeRelativePath` becomes byte-based, and every `from_utf8_lossy`/`to_string_lossy` on key paths is removed.
  2. The producer emits lossless bytes and never rewrites `\` (R4). Windows and macOS producers use their native encodings.
  3. `LocalNamePolicy` per target filesystem: probe plus OS defaults plus error-driven fallback. PUA mapping and collision aliases.
  4. A name-mapping table in `mirror_state`, with reverse mapping in the watcher.
  5. `SafeRoot` on `cap-std`: handle-relative mkdir, open, rename and unlink, `RESOLVE_NO_SYMLINKS` semantics, temp-plus-rename writes.
  6. `CompatWarning` activity events and the compat list API; UI as a child story.
- **Pros:**
  - It meets the owner goal fully.
  - It closes D1–D7.
  - One contract (TB-DOC-KEY v2) for both producer and consumer.
- **Cons:**
  - Large (L).
  - New dependencies (`cap-std`, `unicode-normalization`).
  - Windows and macOS code paths cannot be CI-tested today. A Windows and macOS CI job is required (GitHub Actions `windows-latest`/`macos-latest` for `cargo test -p backend --lib sync::`), at a CI-minute cost.
- **Effort:** L. Ship it in slices:
  1. B1 = wire grammar plus producer fix plus Linux cap-std (fixes D1–D7 on Linux, which is production).
  2. B2 = the mapping table plus `LocalNamePolicy` for case-insensitive and SMB targets.
  3. B3 = Windows and macOS materializers plus CI.
  4. B4 = UI.

### Candidate C: Restrict to a portable subset (the previous analysis's allowlist)

- **Changes:** reject everything not portable to Windows (`\`, `:`, trailing dot or space, `CON`, …) at the wire.
- **Pros:** simplest; no mapping table needed.
- **Cons:** **it contradicts the binding owner goal** (it blocks legitimate Linux and macOS names). It is listed only to record that it was considered and rejected.

### Recommendation

- **Candidate B, delivered in slices B1 → B4.**
- B1 alone fixes every currently reachable defect on the production platform, and it is a prerequisite for the rest.
- B2 matters for NAS and SMB even on Linux-only deployments, because case-insensitive SMB-mounted mirror roots exist today on Synology and QNAP. Do it next.

## Migration from the current parser

- **Keys already in replicas.**
  - Every key accepted today (UTF-8, no `\ : NUL`, possibly non-canonical) is a superset-compatible subset of v2, **except** non-canonical forms (`a//b`, `./a`, `a/`), which v2 rejects.
  - The watcher never produced those, so the expected count on real replicas is 0.
  - Add a one-time startup audit: scan `file:` keys, count v2 rejects per share, and log and record them as conflicts. Do not delete anything.
- **Keys rejected today but valid in v2** (`a:b`, `a\b` written by a future fixed producer):
  - On upgraded receivers they start materializing. On non-upgraded receivers they keep being skipped with a conflict row, which is today's behavior. There is no data loss and no new hazard.
- **Non-UTF-8 names are not in that set** (2026-11-15, PR #490): they never reached the old
  parser at all — the producer's `to_string_lossy` had already replaced their bytes — and v2
  refuses them at the grammar, so they have no wire form to migrate.
- **Producer change D1** (`a\b` was emitted as `a/b`):
  - An existing replica may hold `file:a/b` for a Linux file that is really named `a\b`.
  - After the upgrade, the producer emits `file:a\b` and deletes nothing, so `a/b` becomes orphaned on peers.
  - Mitigation: at the first watcher scan after the upgrade, if a local file `a\b` exists and the key `file:a/b` exists with no local `a/b`, emit a delete for `file:a/b`. This is cheap, but it needs a test. Expected count on the current hosts: 0 (to verify with a one-off scan).
- **Mixed-version peers:**
  - Old peers reject `a:b` and `a\b` (a skip plus a conflict row); they never mis-write.
  - Old peers _accept_ non-canonical keys that new peers reject. Only a malicious peer emits those, so the behavior is unchanged from today.
  - **No protocol version bump is required.** The `file:` prefix stays.
- **Spec:** update TB-DOC-KEY in the Story 92 living docs to v2, binding it to the table tests and property tests.

## Risks & Gaps

- **Technical:**
  - **Windows and macOS paths are untested in CI.** Mitigation: add CI matrix jobs in B3. Until then, the code is behind `cfg(windows)`/`cfg(target_os="macos")` and documented as unsupported.
  - **cap-std Windows junction handling.** Its semantics are assumed, not verified. Mitigation: write a Windows integration test that creates a junction to the outside and asserts a refusal.
  - **Docker seccomp or old kernel without `openat2`.** cap-std falls back to its manual resolver, which is still race-free per component. Mitigation: a startup log line records which mode is active.
  - **Mapping-table corruption or loss** (for example, the state DB is deleted while the mirror is kept). Reverse mapping is lost, and aliased local files would be emitted as new keys. Mitigation: deterministic re-derivation. On rebuild, any local name containing U+F000-U+F0FF PUA characters, or matching the ` (case conflict N)` pattern, is first matched against the manifest by forward-mapping every wire key. Exact matches restore the row.
  - **The PUA range collides with real PUA usage** (rare; Apple's logo character U+F8FF is outside the U+F000-U+F0FF range). Mitigation: table-authoritative reverse mapping (§1.4).
  - **Temp-plus-rename changes the inode.** This breaks hardlinks the user _wanted_, and it loses ACLs and xattrs on NAS (Synology ACLs!). Mitigation: copy the permission bits. For ACLs and xattrs, best-effort copy on Linux via `fgetxattr`/`fsetxattr` (to verify which Synology ACL format is in use: `system.nfs4_acl`? `security.synoacl`?). Otherwise warn. **Partly UNMITIGATED** until verified on real NAS hardware.
  - **Case-insensitivity per directory** (ext4 `+F`, Windows per-directory case sensitivity). The probe is per root. Mitigation: error-driven fallback at create.
- **Product / UX:**
  - Users may be confused by PUA names in Explorer, where they render as boxes or odd glyphs. Mitigation: the Compatibility list shows the original names, plus a docs page.
  - Warning fatigue on large NAS shares. Mitigation: aggregate per directory and per reason, with per-share acceptance.
- **Knowledge gaps:**
  - The real distribution of incompatible names on the owner's NAS shares is unknown. Suggestion: a dry-run portability report CLI (`kinhive portability-report <dir>`) could quantify it before B2 and B3.
  - ZFS `normalization` and `casesensitivity` defaults on TrueNAS SMB presets are unverified.
  - Synology `@eaDir` contains thumbnails per file. Whether to ignore it by default is a product call.

## Open Questions

1. **Symlinks inside the root that point inside the root — RESOLVED (owner, 2026-11-12): refuse them all.** Materialization keeps `RESOLVE_NO_SYMLINKS` and treats an existing symlink at any component as a conflict, as DOC-KEY-006 already states. The reason is **not** containment: the cage holds either way, because every write lands as a fresh inode renamed into place (DOC-KEY-007), so a peer can never write _through_ an existing link, only replace a name inside the root. The reason is **identity**: the whole mirror model is keyed by path, and a link that points inside the root makes two wire keys name one inode.
   - `a/f` and `link/f` (with `link -> a`) are distinct wire keys, distinct `mirror_state` rows and distinct name-map entries, but one file. Nothing in the model knows they are the same inode.
   - The watcher and the apply path disagree about links: the watcher walks with `follow_links(false)` and keeps only `is_file()` entries, so it never sees a link, while apply would traverse one. A peer writing `link/f` lands in `a/f`; the local scan then finds an untracked `a/f` and publishes it as a **new key**, so one file becomes two on the wire and the peer that sent `link/f` gets `a/f` back. A delete cascades the same way.
   - **Selective sync breaks hardest.** `PathKind::Available` means "in the manifest, not on disk". With an inside-pointing link that is false: `link/f` can be `Available` while its bytes sit on disk under `a/f`. The selection is lexical (`SelectionMatcher::selects_rel` compares strings), so `a/**` and `link/**` can get different verdicts for one inode; selecting only `link/**` materializes through the link, records `link/f` as `Mirrored`, leaves `a/f` with no row, and the local scan publishes a key the user never selected. `GET /api/shares/{id}/available` then reports a path as not downloaded while its bytes are on disk, and the `MarkAvailable`/`Forget` arithmetic (SYNC-012, SYNC-013) assumes `Available` implies absent.
   - `rename` and `RENAME_NOREPLACE` stop meaning what they say: `rename("a/f", "link/f")` is a no-op on one inode while the state records the new path and drops the old, and a `CreateNew` checks the directory entry `link/f`, not the inode, so it can replace an existing `a/f` — the "occupied name is never silently replaced" guarantee becomes a check on a path rather than on an inode.
   - The name map resolves segments through `list_dir` of the parent and tracks `claimed_children` per local path, so `a` and `link` are two directories to it and one to the filesystem; on a case-insensitive root `Link`, `link` and `a` collapse further, and one wire name can take two different aliases.
   - The disk preflight measures free space per filesystem: a link (or bind mount) inside the root that crosses a mount passes the preflight and then runs out of space mid-apply. That is open question 6 below.
   - The kernel does not offer the middle ground the question implies. `RESOLVE_BENEATH` rejects **every** absolute symlink, including one pointing inside the root (`EXDEV`), so "follow only the links that stay inside" is not a flag. `RESOLVE_IN_ROOT` does follow them, but silently reinterprets an absolute target as relative to the root, so the user's link stops pointing where it pointed. Following exactly the inside-pointing links requires a userspace `canonicalize`, which is check-then-use.
   - **If links are ever wanted, replicate them as entries, not as traversal.** A link becomes its own node kind on the wire, materialized as a link and never followed: the path stays the identity, the selection and the name map keep working unchanged, and the change is smaller than teaching every structure about inode aliases. Out of scope for Story 71; a separate story if it is ever wanted.
2. **Local symlinks on the sharer side:** today the watcher ignores them (`follow_links(false)`). Should sharing a symlink as a link be a future feature? Recommendation: out of scope; keep ignoring them, with a portability warning "symlink not shared".
3. **Wire limits — RESOLVED (owner, 2026-10-25): raise them.** New limits: 1020 bytes per segment, 16 KiB total path length, depth 256. Today's 255/4096 rejects legal Windows and macOS names with non-ASCII characters; the owner approved raising them without reservation.
4. **NAS metadata dirs — RESOLVED (owner, 2026-10-25): default-excluded.** `@eaDir`, `#recycle`, `#snapshot`, `.DS_Store`, `Thumbs.db` are excluded by default at share creation, shown pre-checked in the UI; the user can uncheck to include them.
5. **Reserved-name mapping form:** map the first character to PUA (`\u{F043}ON`), or append a PUA marker? This needs a compatibility check with how WSL and Cygwin represent `CON` (**unverified** whether they map reserved device names at all).
6. **`RESOLVE_NO_XDEV`:** off by default (recommended for Docker and NAS nesting), or opt-in per share?
7. **`fsync` per write:** keep it default-on for NAS HDD arrays, or make it per share?
8. **Slicing:** confirm that Story 71 covers B1 and B2 (Linux production plus case-insensitive targets), and that B3 (Windows and macOS materializers plus CI) and B4 (UI) are follow-up stories.

## Ready-for-Canvas Checklist

- [x] Business goal and hard/soft rule split grounded in the owner's binding statement
- [x] Code surface mapped with file and line citations, and defects D1–D7 verified by reading the code
- [x] Prior art surveyed with sources; unverified claims marked
- [x] Candidates with pros and cons and a recommendation (B, sliced)
- [x] Migration and backward compatibility analysed (no protocol bump)
- [x] Open questions 3 and 4 answered by the owner (2026-10-25): raise wire limits; default-exclude NAS metadata dirs
- [x] Open question 1 answered by the owner (2026-11-12): refuse every symlink during materialization; the reason is path-keyed identity, not containment. Replicating a link as its own entry is a separate story if it is ever wanted
- [ ] Open questions 5 and 8 answered by the owner
- [ ] Verify the `openat2` availability on the mikr.us kernel and Docker (`uname -r`, Docker version)
- [ ] One-off scan of the current replicas for non-canonical and `\`-bearing keys (expected 0)
- [ ] Decide the CI matrix budget for Windows and macOS (needed for B3)
