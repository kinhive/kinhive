//! Filesystem application of reconciliation plans.
//!
//! Every operation is bound to the mirror root's directory handles via
//! [`SafeRoot`]: symlinks at or inside the target are refused, and writes land
//! as a fresh inode through a temporary file plus rename. Segments the OS
//! cannot store are mapped through [`LocalNamePolicy`] and the name map.
//!
//! See `specs/sync-reconciliation.md` for the containment and naming contract.
use std::path::Path;

use crate::mirror_state::PathKind;
use crate::reconciler::ReconciliationAction;
use crate::sync::name_map::{CompatEntry, NameMapIndex, resolve_wire_path};
use crate::sync::name_policy::{LocalNamePolicy, NameMappingReason};
use crate::sync::safe_path::SafeRelativePath;
use crate::sync::safe_root::{ChunkSource, ContainmentError, LocalRelPath, SafeRoot, WriteMode};

/// Where the content of one action comes from.
///
/// A file's content is never held in memory between the fetch and the write:
/// it is either empty, streamed out of the blob store, or (for a rename whose
/// content is already local) nothing at all.
#[derive(Debug)]
pub enum FsApplyContent {
    /// The action writes no content: a delete, or a rename that moves the
    /// existing file.
    None,
    /// A zero-byte file.
    Empty,
    /// A blob in the local store, streamed into the destination.
    Blob(Box<dyn ChunkSource>),
}

#[derive(Debug)]
pub struct FsApplyWork {
    pub action: ReconciliationAction,
    pub content: FsApplyContent,
}

#[derive(Debug)]
pub enum FsApplyResultKind {
    Success {
        path_kind: PathKind,
        content_hash: Option<String>,
        last_seen_revision: Option<String>,
        renamed_from: Option<String>,
    },
    DeleteSuccess,
    /// The projection row was dropped without touching the filesystem: the
    /// path had no local file behind it.
    ForgetSuccess,
    /// The entry could not be materialized (symlink refusal, unrepresentable
    /// name). Recorded in the per-share compatibility list.
    NotMaterialized {
        reason: NameMappingReason,
        message: String,
    },
    Error {
        message: String,
    },
}

#[derive(Debug)]
pub struct FsApplyResult {
    pub relative_path: String,
    pub kind: FsApplyResultKind,
}

/// Everything one apply batch produced: per-action results plus the
/// name-map rows to persist (aliases and not-materialized entries).
#[derive(Debug, Default)]
pub struct ApplyOutcome {
    pub results: Vec<FsApplyResult>,
    pub compat_entries: Vec<CompatEntry>,
}

/// Apply a batch with a freshly probed name policy and an empty name map.
pub fn apply_batch(root_path: &Path, batch: Vec<FsApplyWork>) -> Vec<FsApplyResult> {
    let mut index = NameMapIndex::default();
    apply_batch_with_names(root_path, batch, &mut index).results
}

/// Apply a batch against the share's existing name map; new rows are
/// returned in [`ApplyOutcome::compat_entries`] for persistence.
pub fn apply_batch_with_names(
    root_path: &Path,
    batch: Vec<FsApplyWork>,
    index: &mut NameMapIndex,
) -> ApplyOutcome {
    apply_batch_with_policy(root_path, batch, index, LocalNamePolicy::detect(root_path))
}

/// Apply a batch under an explicit name policy (tests inject probed root
/// capabilities this way).
pub fn apply_batch_with_policy(
    root_path: &Path,
    batch: Vec<FsApplyWork>,
    index: &mut NameMapIndex,
    policy: LocalNamePolicy,
) -> ApplyOutcome {
    let mut outcome = ApplyOutcome::default();
    let root = match SafeRoot::new(root_path) {
        Ok(root) => root,
        Err(err) => {
            for work in batch {
                outcome.results.push(FsApplyResult {
                    relative_path: action_wire_path(&work.action),
                    kind: FsApplyResultKind::Error {
                        message: format!("unable to anchor the mirror root: {err}"),
                    },
                });
            }
            return outcome;
        }
    };

    for work in batch {
        let FsApplyWork { action, content } = work;
        let (result, entries) = apply_one(&root, &policy, index, action, content);
        outcome.compat_entries.extend(entries);
        outcome.results.push(result);
    }
    outcome
}

fn apply_one(
    root: &SafeRoot,
    policy: &LocalNamePolicy,
    index: &mut NameMapIndex,
    action: ReconciliationAction,
    mut content: FsApplyContent,
) -> (FsApplyResult, Vec<CompatEntry>) {
    let relative_path = action_wire_path(&action);
    let mut entries: Vec<CompatEntry> = Vec::new();
    match apply_action(root, policy, index, &action, &mut content, &mut entries) {
        Ok(kind) => (
            FsApplyResult {
                relative_path,
                kind,
            },
            entries,
        ),
        Err(failure) => {
            let kind = match failure {
                Failure::UnsafeWirePath(message) | Failure::Io(message) => {
                    FsApplyResultKind::Error { message }
                }
                Failure::NotMaterialized { reason, message } => {
                    if entries.is_empty() {
                        entries.push(CompatEntry {
                            wire_path: relative_path.as_bytes().to_vec(),
                            local_path: None,
                            reason,
                        });
                    }
                    FsApplyResultKind::NotMaterialized { reason, message }
                }
            };
            (
                FsApplyResult {
                    relative_path,
                    kind,
                },
                entries,
            )
        }
    }
}

enum Failure {
    UnsafeWirePath(String),
    NotMaterialized {
        reason: NameMappingReason,
        message: String,
    },
    Io(String),
}

impl From<ContainmentError> for Failure {
    fn from(err: ContainmentError) -> Self {
        let message = err.to_string();
        match err {
            ContainmentError::SymlinkRefused(_) => Failure::NotMaterialized {
                reason: NameMappingReason::ContainmentRefused,
                message,
            },
            ContainmentError::Io(io_err) if io_err.raw_os_error() == Some(libc::ENAMETOOLONG) => {
                Failure::NotMaterialized {
                    reason: NameMappingReason::UnrepresentableName,
                    message,
                }
            }
            _ => Failure::Io(message),
        }
    }
}

fn action_wire_path(action: &ReconciliationAction) -> String {
    match action {
        ReconciliationAction::Create { relative_path, .. }
        | ReconciliationAction::Update { relative_path, .. }
        | ReconciliationAction::MarkAvailable { relative_path, .. }
        | ReconciliationAction::Forget { relative_path }
        | ReconciliationAction::Delete { relative_path } => relative_path.clone(),
        ReconciliationAction::Rename { to_path, .. } => to_path.clone(),
    }
}

fn resolve(
    root: &SafeRoot,
    policy: &LocalNamePolicy,
    index: &mut NameMapIndex,
    relative_path: &str,
    entries: &mut Vec<CompatEntry>,
) -> Result<LocalRelPath, Failure> {
    let wire = parse_wire(relative_path)?;
    let resolved = resolve_wire_path(policy, index, &wire, |parent| root.list_dir(parent))
        .map_err(Failure::from)?;
    entries.extend(resolved.entries);
    Ok(resolved.local)
}

fn parse_wire(relative_path: &str) -> Result<SafeRelativePath, Failure> {
    SafeRelativePath::parse(relative_path.as_bytes())
        .map_err(|e| Failure::UnsafeWirePath(format!("unsafe wire path: {e}")))
}

fn apply_action(
    root: &SafeRoot,
    policy: &LocalNamePolicy,
    index: &mut NameMapIndex,
    action: &ReconciliationAction,
    content: &mut FsApplyContent,
    entries: &mut Vec<CompatEntry>,
) -> Result<FsApplyResultKind, Failure> {
    match action {
        ReconciliationAction::Create {
            relative_path,
            content_hash,
            last_seen_revision,
        } => {
            let content = require_content(content, relative_path)?;
            write_mapped(
                root,
                policy,
                index,
                relative_path,
                content,
                WriteMode::CreateNew,
                entries,
            )?;
            Ok(FsApplyResultKind::Success {
                path_kind: PathKind::Mirrored,
                content_hash: Some(content_hash.clone()),
                last_seen_revision: Some(last_seen_revision.clone()),
                renamed_from: None,
            })
        }
        ReconciliationAction::Update {
            relative_path,
            new_content_hash,
            last_seen_revision,
            ..
        } => {
            let content = require_content(content, relative_path)?;
            write_mapped(
                root,
                policy,
                index,
                relative_path,
                content,
                WriteMode::Replace,
                entries,
            )?;
            Ok(FsApplyResultKind::Success {
                path_kind: PathKind::Mirrored,
                content_hash: Some(new_content_hash.clone()),
                last_seen_revision: Some(last_seen_revision.clone()),
                renamed_from: None,
            })
        }
        ReconciliationAction::Rename {
            from_path,
            to_path,
            content_hash,
            last_seen_revision,
        } => {
            let content = require_content(content, to_path)?;
            let from_local = resolve(root, policy, index, from_path, entries)?;
            let to_local = resolve(root, policy, index, to_path, entries)?;
            match root.rename(&from_local, &to_local) {
                Ok(()) => {}
                Err(
                    err @ (ContainmentError::SymlinkRefused(_) | ContainmentError::EscapesRoot(_)),
                ) => return Err(err.into()),
                Err(_) => {
                    if let Some(parent) = to_local.parent() {
                        root.ensure_dir_all(&parent)?;
                    }
                    write_content(root, &to_local, content, WriteMode::Replace)?;
                    match root.remove_file(&from_local) {
                        Ok(()) => {}
                        // Nothing left to delete: the old entry or its parent
                        // directory was already gone before the rename.
                        Err(ContainmentError::Io(err))
                            if err.kind() == std::io::ErrorKind::NotFound => {}
                        Err(err) => return Err(err.into()),
                    }
                }
            }
            Ok(FsApplyResultKind::Success {
                path_kind: PathKind::Mirrored,
                content_hash: Some(content_hash.clone()),
                last_seen_revision: Some(last_seen_revision.clone()),
                renamed_from: Some(from_path.clone()),
            })
        }
        ReconciliationAction::Delete { relative_path } => {
            let local = resolve(root, policy, index, relative_path, entries)?;
            match root.remove_file(&local) {
                Ok(()) => Ok(FsApplyResultKind::DeleteSuccess),
                // Nothing left to delete: the entry is already gone.
                Err(ContainmentError::Io(err)) if err.kind() == std::io::ErrorKind::NotFound => {
                    Ok(FsApplyResultKind::DeleteSuccess)
                }
                Err(err) => Err(err.into()),
            }
        }
        ReconciliationAction::MarkAvailable {
            content_hash,
            last_seen_revision,
            ..
        } => Ok(FsApplyResultKind::Success {
            path_kind: PathKind::Available,
            content_hash: Some(content_hash.clone()),
            last_seen_revision: Some(last_seen_revision.clone()),
            renamed_from: None,
        }),
        ReconciliationAction::Forget { .. } => Ok(FsApplyResultKind::ForgetSuccess),
    }
}

fn require_content<'a>(
    content: &'a mut FsApplyContent,
    relative_path: &str,
) -> Result<&'a mut FsApplyContent, Failure> {
    match content {
        FsApplyContent::None => Err(Failure::Io(format!(
            "action for '{relative_path}' has no content"
        ))),
        other => Ok(other),
    }
}

/// Write `content` to an already-resolved local path.
///
/// A blob source is rewound before each pass, so the caller may retry the write
/// (a `CreateNew` under a case-fold collision) without buffering the file.
fn write_content(
    root: &SafeRoot,
    local: &LocalRelPath,
    content: &mut FsApplyContent,
    mode: WriteMode,
) -> Result<(), ContainmentError> {
    match content {
        FsApplyContent::Empty => root.write_atomic(local, &[], mode),
        FsApplyContent::Blob(source) => root.write_atomic_from_chunks(local, source.as_mut(), mode),
        FsApplyContent::None => Err(ContainmentError::Io(std::io::Error::other(
            "action has no content to write",
        ))),
    }
}

fn write_mapped(
    root: &SafeRoot,
    policy: &LocalNamePolicy,
    index: &mut NameMapIndex,
    relative_path: &str,
    content: &mut FsApplyContent,
    mode: WriteMode,
    entries: &mut Vec<CompatEntry>,
) -> Result<(), Failure> {
    let local = resolve(root, policy, index, relative_path, entries)?;
    if let Some(parent) = local.parent() {
        root.ensure_dir_all(&parent)?;
    }
    match write_content(root, &local, content, mode) {
        Ok(()) => Ok(()),
        Err(ContainmentError::AlreadyExists(_)) if mode == WriteMode::CreateNew => {
            // A fold-collision slipped past the sibling listing (raced local
            // create) or the name is genuinely occupied: alias the newcomer
            // when a distinct name blocks it, otherwise update in place.
            let parent = local.parent().unwrap_or_default();
            let mut taken = root.list_dir(&parent)?;
            taken.extend(index.claimed_children(&parent));
            let name = local.file_name().to_vec();
            let blocking = taken
                .iter()
                .find(|other| **other != name && policy.fold(other) == policy.fold(&name));
            let Some(blocking) = blocking else {
                return write_content(root, &local, content, WriteMode::Replace)
                    .map_err(Failure::from);
            };
            let reason = policy
                .collision_reason(&name, blocking)
                .unwrap_or(NameMappingReason::CaseCollision);
            let alias = {
                let mut n = 2;
                loop {
                    let candidate = policy.alias_segment(&name, n);
                    if !taken
                        .iter()
                        .any(|other| policy.fold(other) == policy.fold(&candidate))
                    {
                        break candidate;
                    }
                    n += 1;
                }
            };
            let aliased = parent.join_segment(&alias).map_err(Failure::from)?;
            write_content(root, &aliased, content, WriteMode::CreateNew).map_err(Failure::from)?;
            let entry = CompatEntry {
                wire_path: relative_path.as_bytes().to_vec(),
                local_path: Some(aliased.as_bytes()),
                reason,
            };
            index.insert(&entry);
            entries.push(entry);
            Ok(())
        }
        Err(err) => Err(err.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sync::name_policy::{FsCapabilities, NameTarget};
    use crate::sync::safe_root::ChunkSource;
    use bytes::Bytes;
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    /// Content held in memory, handed out four bytes at a time so a write that
    /// spans several chunks is exercised.
    #[derive(Debug)]
    struct MemorySource {
        bytes: Bytes,
        position: usize,
    }

    impl MemorySource {
        fn new(bytes: &[u8]) -> Self {
            Self {
                bytes: Bytes::copy_from_slice(bytes),
                position: 0,
            }
        }
    }

    impl ChunkSource for MemorySource {
        fn expected_len(&self) -> u64 {
            self.bytes.len() as u64
        }

        fn next_chunk(&mut self) -> Option<std::io::Result<Bytes>> {
            if self.position >= self.bytes.len() {
                return None;
            }
            let end = (self.position + 4).min(self.bytes.len());
            let chunk = self.bytes.slice(self.position..end);
            self.position = end;
            Some(Ok(chunk))
        }

        fn rewind(&mut self) -> std::io::Result<()> {
            self.position = 0;
            Ok(())
        }
    }

    fn staged(bytes: &[u8]) -> FsApplyContent {
        FsApplyContent::Blob(Box::new(MemorySource::new(bytes)))
    }

    fn create(path: &str, content_hash: &str, rev: u64) -> FsApplyWork {
        FsApplyWork {
            action: ReconciliationAction::Create {
                relative_path: path.to_string(),
                content_hash: content_hash.to_string(),
                last_seen_revision: rev.to_string(),
            },
            content: staged(b"payload"),
        }
    }

    fn update(path: &str, content_hash: &str, rev: u64) -> FsApplyWork {
        FsApplyWork {
            action: ReconciliationAction::Update {
                relative_path: path.to_string(),
                old_content_hash: "old".to_string(),
                new_content_hash: content_hash.to_string(),
                last_seen_revision: rev.to_string(),
            },
            content: staged(b"updated"),
        }
    }

    fn delete(path: &str) -> FsApplyWork {
        FsApplyWork {
            action: ReconciliationAction::Delete {
                relative_path: path.to_string(),
            },
            content: FsApplyContent::None,
        }
    }

    fn rename(from: &str, to: &str) -> FsApplyWork {
        FsApplyWork {
            action: ReconciliationAction::Rename {
                from_path: from.to_string(),
                to_path: to.to_string(),
                content_hash: "h".to_string(),
                last_seen_revision: 2.to_string(),
            },
            content: staged(b"moved"),
        }
    }

    fn apply(root: &Path, works: Vec<FsApplyWork>) -> Vec<FsApplyResult> {
        apply_batch(root, works)
    }

    fn find_entries(root: &Path) -> Vec<PathBuf> {
        walkdir::WalkDir::new(root)
            .follow_links(false)
            .into_iter()
            .filter_map(|e| e.ok())
            .map(|e| e.into_path())
            .collect()
    }

    fn read(root: &Path, path: &str) -> Option<Vec<u8>> {
        std::fs::read(root.join(path)).ok()
    }

    fn case_insensitive() -> LocalNamePolicy {
        LocalNamePolicy::for_target(
            NameTarget::Posix,
            FsCapabilities {
                case_insensitive: true,
                normalization_insensitive: false,
            },
        )
    }

    /// Two `..`-carrying keys and other non-canonical forms never touch the
    /// filesystem.
    ///
    /// Spec: specs/sync-reconciliation.md § "Peer Path Safety" (DOC-KEY-001)
    #[test]
    fn non_canonical_paths_are_rejected_without_touching_the_filesystem() {
        let dir = tempfile::tempdir().expect("tempdir");
        let results = apply(
            dir.path(),
            vec![
                create("a//b.txt", "h", 1),
                create("./a.txt", "h", 1),
                create("a/../b.txt", "h", 1),
                create("a/b/", "h", 1),
            ],
        );
        for r in &results {
            assert!(
                matches!(r.kind, FsApplyResultKind::Error { .. }),
                "unexpected result for {}: {:?}",
                r.relative_path,
                r.kind
            );
        }
        assert_eq!(find_entries(dir.path()).len(), 1, "root only");
    }

    /// Cage escapes (`..`, absolute paths, NUL) are rejected before the
    /// filesystem is touched.
    ///
    /// Spec: specs/sync-reconciliation.md § "Peer Path Safety" (DOC-KEY-001)
    #[test]
    fn traversal_paths_are_rejected_before_touching_the_filesystem() {
        let dir = tempfile::tempdir().expect("tempdir");
        let works = vec![
            create("../escaped.txt", "h", 1),
            create("dir/../../escaped.txt", "h", 1),
            create("a/./b.txt", "h", 1),
            create("a\0/b.txt", "h", 1),
            create("/absolute.txt", "h", 1),
            delete("../escaped.txt"),
            rename("ok.txt", "../escaped.txt"),
        ];
        let results = apply(dir.path(), works);
        for r in &results {
            assert!(
                matches!(r.kind, FsApplyResultKind::Error { .. }),
                "unexpected result for {}: {:?}",
                r.relative_path,
                r.kind
            );
        }
        assert_eq!(find_entries(dir.path()).len(), 1, "no files were created");
    }

    /// Absolute keys and NUL payloads are rejected too.
    ///
    /// Spec: specs/sync-reconciliation.md § "Peer Path Safety" (DOC-KEY-001)
    #[test]
    fn absolute_paths_are_rejected() {
        let dir = tempfile::tempdir().expect("tempdir");
        let results = apply(
            dir.path(),
            vec![create("/etc/passwd", "h", 1), create("a\0b", "h", 1)],
        );
        for r in &results {
            assert!(matches!(r.kind, FsApplyResultKind::Error { .. }));
        }
        assert_eq!(find_entries(dir.path()).len(), 1);
    }

    /// Names any OS legitimately allows materialize byte for byte: `a\b`,
    /// `meeting 10:30.txt`, `CON`, trailing dots and non-UTF-8 bytes all
    /// round-trip without substitution.
    ///
    /// Spec: specs/sync-reconciliation.md § "Peer Path Safety" (DOC-KEY-002)
    #[test]
    fn awkward_but_legal_names_materialize_verbatim() {
        let dir = tempfile::tempdir().expect("tempdir");
        let names = [
            String::from_utf8_lossy(b"meeting 10:30.txt").into_owned(),
            String::from_utf8_lossy(b"a\\b").into_owned(),
            "cafe\u{301}.txt".to_string(),
            String::from_utf8_lossy(b"deep/nested/path with spaces/file").into_owned(),
        ];
        let mut works = vec![
            create("CON", "h", 1),
            create("a.", "h", 1),
            create("a ", "h", 1),
        ];
        for name in &names {
            works.push(create(name, "h", 1));
        }
        let results = apply(dir.path(), works);
        for r in &results {
            assert!(
                matches!(r.kind, FsApplyResultKind::Success { .. }),
                "unexpected result for {}: {:?}",
                r.relative_path,
                r.kind
            );
        }

        let entries = find_entries(dir.path());
        assert!(entries.contains(&dir.path().join("CON")));
        assert!(entries.contains(&dir.path().join("a.")));
        assert!(entries.contains(&dir.path().join("a ")));
        for name in &names {
            assert!(entries.contains(&dir.path().join(name)), "{name} missing");
        }
    }

    /// Deleting one file never touches its siblings.
    ///
    /// Spec: specs/sync-reconciliation.md § "Peer Path Safety" (DOC-KEY-007)
    #[test]
    fn delete_removes_only_the_targeted_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        apply(
            dir.path(),
            vec![create("keep.txt", "h", 1), create("remove.txt", "h", 1)],
        );
        let results = apply(dir.path(), vec![delete("remove.txt")]);
        assert!(matches!(results[0].kind, FsApplyResultKind::DeleteSuccess));
        assert_eq!(read(dir.path(), "remove.txt"), None);
        assert_eq!(read(dir.path(), "keep.txt"), Some(b"payload".to_vec()));
    }

    /// Deleting an already-gone file is a success: the mirror converges.
    ///
    /// Spec: specs/sync-reconciliation.md § "Peer Path Safety" (DOC-KEY-007)
    #[test]
    fn delete_not_found_is_treated_as_success() {
        let dir = tempfile::tempdir().expect("tempdir");
        let results = apply(
            dir.path(),
            vec![delete("missing.txt"), delete("missing/dir/f.txt")],
        );
        for r in &results {
            assert!(
                matches!(r.kind, FsApplyResultKind::DeleteSuccess),
                "{:?}",
                r.kind
            );
        }
    }

    /// A write the filesystem refuses (a directory sits at the target) is an
    /// error result, never a silent clobber.
    ///
    /// Spec: specs/sync-reconciliation.md § "Peer Path Safety" (DOC-KEY-007)
    #[test]
    fn write_failure_returns_error_result() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir(dir.path().join("file.txt")).expect("dir at target");
        let results = apply(dir.path(), vec![create("file.txt", "h", 1)]);
        assert!(matches!(results[0].kind, FsApplyResultKind::Error { .. }));
        assert!(
            dir.path().join("file.txt").is_dir(),
            "the directory is untouched"
        );
    }

    /// Renames can neither read outside the root nor write outside it.
    ///
    /// Spec: specs/sync-reconciliation.md § "Peer Path Safety" (DOC-KEY-001)
    #[test]
    fn rename_cannot_move_files_across_the_root_boundary() {
        let dir = tempfile::tempdir().expect("tempdir");
        let results = apply(
            dir.path(),
            vec![
                rename("../outside.txt", "in.txt"),
                rename("in.txt", "../escaped.txt"),
            ],
        );
        for r in &results {
            assert!(
                matches!(r.kind, FsApplyResultKind::Error { .. }),
                "{:?}",
                r.kind
            );
        }
        assert_eq!(find_entries(dir.path()).len(), 1, "no files were created");
    }

    /// A delete whose parent chain contains a symlink is refused: nothing
    /// outside the root is removed and the entry is recorded as not
    /// materialized with a containment reason (AC 6).
    ///
    /// Spec: specs/sync-reconciliation.md § "Peer Path Safety" (DOC-KEY-006)
    #[test]
    fn delete_through_symlinked_parent_is_refused() {
        let outside = tempfile::tempdir().expect("outside");
        let root = tempfile::tempdir().expect("root");
        let victim = outside.path().join("victim.txt");
        std::fs::write(&victim, b"v").expect("victim");
        std::os::unix::fs::symlink(outside.path(), root.path().join("evil")).expect("symlink");

        let results = apply(root.path(), vec![delete("evil/victim.txt")]);
        assert!(
            matches!(
                &results[0].kind,
                FsApplyResultKind::NotMaterialized {
                    reason: NameMappingReason::ContainmentRefused,
                    ..
                }
            ),
            "got {:?}",
            results[0].kind
        );
        assert!(victim.exists(), "nothing outside the root is removed");
    }

    /// A rename whose parent chain contains a symlink falls back without
    /// writing through the symlink: the outside file is untouched and the
    /// refusal is recorded as not materialized (AC 6).
    ///
    /// Spec: specs/sync-reconciliation.md § "Peer Path Safety" (DOC-KEY-006)
    #[test]
    fn rename_through_symlinked_parent_is_refused() {
        let outside = tempfile::tempdir().expect("outside");
        let root = tempfile::tempdir().expect("root");
        std::os::unix::fs::symlink(outside.path(), root.path().join("evil")).expect("symlink");
        let results = apply(root.path(), vec![rename("ok.txt", "evil/moved.txt")]);
        assert!(
            matches!(
                &results[0].kind,
                FsApplyResultKind::NotMaterialized {
                    reason: NameMappingReason::ContainmentRefused,
                    ..
                }
            ),
            "got {:?}",
            results[0].kind
        );
        assert_eq!(read(outside.path(), "moved.txt"), None);
    }

    /// A rename whose source is a symlink is refused immediately without
    /// falling back to writing or overwriting the destination (DOC-KEY-006).
    ///
    /// Spec: specs/sync-reconciliation.md § "Peer Path Safety" (DOC-KEY-006)
    #[test]
    fn rename_from_symlink_is_refused_without_materializing_destination() {
        let outside = tempfile::tempdir().expect("outside");
        let victim = outside.path().join("victim.txt");
        std::fs::write(&victim, b"outside").expect("victim");

        let root = tempfile::tempdir().expect("root");
        std::os::unix::fs::symlink(&victim, root.path().join("link.txt")).expect("symlink");
        std::fs::write(root.path().join("existing.txt"), b"keep").expect("existing");

        let results = apply(
            root.path(),
            vec![
                rename("link.txt", "existing.txt"),
                rename("link.txt", "dir2/new.txt"),
            ],
        );
        for r in &results {
            assert!(
                matches!(
                    &r.kind,
                    FsApplyResultKind::NotMaterialized {
                        reason: NameMappingReason::ContainmentRefused,
                        ..
                    }
                ),
                "got {:?} for {}",
                r.kind,
                r.relative_path
            );
        }
        assert_eq!(
            read(root.path(), "existing.txt"),
            Some(b"keep".to_vec()),
            "existing destination must not be overwritten when rename source is a symlink"
        );
        assert_eq!(
            read(root.path(), "dir2/new.txt"),
            None,
            "new destination must not be created when rename source is a symlink"
        );
        assert!(
            !root.path().join("dir2").exists(),
            "destination parent must not be created when rename source is refused"
        );
        assert_eq!(
            read(outside.path(), "victim.txt"),
            Some(b"outside".to_vec())
        );
    }

    /// A rename whose source entry is already gone on disk falls back to
    /// writing the destination and converges as success (DOC-KEY-007).
    ///
    /// Spec: specs/sync-reconciliation.md § "Peer Path Safety" (DOC-KEY-007)
    #[test]
    fn rename_when_source_already_missing_converges_as_success() {
        let dir = tempfile::tempdir().expect("tempdir");
        let results = apply(
            dir.path(),
            vec![
                rename("missing.txt", "moved.txt"),
                rename("missing_dir/old.txt", "moved2.txt"),
            ],
        );
        for r in &results {
            assert!(
                matches!(r.kind, FsApplyResultKind::Success { .. }),
                "expected Success for {}, got {:?}",
                r.relative_path,
                r.kind
            );
        }
        assert_eq!(read(dir.path(), "moved.txt"), Some(b"moved".to_vec()));
        assert_eq!(read(dir.path(), "moved2.txt"), Some(b"moved".to_vec()));
    }

    /// A write through a symlinked parent is refused and recorded as not
    /// materialized with a containment reason; a symlinked target is refused
    /// the same way even when it points inside the root (AC 6).
    ///
    /// Spec: specs/sync-reconciliation.md § "Peer Path Safety" (DOC-KEY-006)
    #[test]
    fn writes_through_or_onto_symlinks_are_refused() {
        let outside = tempfile::tempdir().expect("outside");
        let root = tempfile::tempdir().expect("root");
        std::os::unix::fs::symlink(outside.path(), root.path().join("evil")).expect("symlink");
        std::os::unix::fs::symlink(outside.path().join("victim"), root.path().join("link.txt"))
            .expect("symlink");
        std::fs::write(outside.path().join("victim"), b"original").expect("victim");

        let results = apply(
            root.path(),
            vec![create("evil/x.txt", "h", 1), create("link.txt", "h", 1)],
        );
        for r in &results {
            assert!(
                matches!(
                    &r.kind,
                    FsApplyResultKind::NotMaterialized {
                        reason: NameMappingReason::ContainmentRefused,
                        ..
                    }
                ),
                "got {:?} for {}",
                r.kind,
                r.relative_path
            );
        }
        assert_eq!(read(outside.path(), "x.txt"), None);
        assert_eq!(read(outside.path(), "victim"), Some(b"original".to_vec()));
    }

    /// Updating a hardlink to a file outside the root leaves the outside file
    /// unchanged: the mirror file gets a fresh inode with the new content
    /// (AC 7).
    ///
    /// Spec: specs/sync-reconciliation.md § "Peer Path Safety" (DOC-KEY-007)
    #[test]
    fn hardlinks_to_outside_files_are_not_written_through() {
        let outside = tempfile::tempdir().expect("outside");
        let root = tempfile::tempdir().expect("root");
        let victim = outside.path().join("victim");
        std::fs::write(&victim, b"original").expect("victim");
        std::fs::hard_link(&victim, root.path().join("f")).expect("hardlink");

        let results = apply(root.path(), vec![update("f", "h", 2)]);
        assert!(matches!(results[0].kind, FsApplyResultKind::Success { .. }));
        assert_eq!(read(outside.path(), "victim"), Some(b"original".to_vec()));
        assert_eq!(read(root.path(), "f"), Some(b"updated".to_vec()));
    }

    /// A directory swapped for a symlink mid-apply cannot redirect a write
    /// outside the root: handle-bound operations either refuse the symlink or
    /// land in the real directory (AC 6, race).
    ///
    /// Spec: specs/sync-reconciliation.md § "Peer Path Safety" (DOC-KEY-006)
    #[test]
    fn symlink_race_cannot_redirect_writes_outside_the_root() {
        let outside = tempfile::tempdir().expect("outside");
        let outside_target = outside.path().join("elsewhere");
        std::fs::create_dir(&outside_target).expect("outside target");
        let root = tempfile::tempdir().expect("root");

        let stop = Arc::new(AtomicBool::new(false));
        let flipper = {
            let stop = Arc::clone(&stop);
            let race = root.path().join("race");
            let backup = root.path().join("race.bak");
            let outside_target = outside_target.clone();
            std::thread::spawn(move || {
                while !stop.load(Ordering::Relaxed) {
                    if std::fs::symlink_metadata(&race)
                        .map(|m| m.is_dir())
                        .unwrap_or(false)
                    {
                        let _ = std::fs::rename(&race, &backup);
                        let _ = std::os::unix::fs::symlink(&outside_target, &race);
                    } else {
                        let _ = std::fs::remove_file(&race);
                        let _ = std::fs::rename(&backup, &race);
                    }
                }
            })
        };

        for _ in 0..200 {
            let results = apply(root.path(), vec![create("race/x.txt", "h", 1)]);
            for r in &results {
                assert!(
                    matches!(
                        r.kind,
                        FsApplyResultKind::Success { .. }
                            | FsApplyResultKind::NotMaterialized { .. }
                            | FsApplyResultKind::Error { .. }
                    ),
                    "unexpected result kind"
                );
            }
        }
        stop.store(true, Ordering::Relaxed);
        flipper.join().expect("flipper");

        assert_eq!(
            read(&outside_target, "x.txt"),
            None,
            "the race never writes outside the root"
        );
        for candidate in ["race/x.txt", "race.bak/x.txt"] {
            if let Some(content) = read(root.path(), candidate) {
                assert_eq!(content, b"payload".to_vec(), "writes stay inside the root");
            }
        }
    }

    /// On a case-insensitive root, `A.txt` then `a.txt` produce one plain file
    /// and one alias, with a `CaseCollision` compatibility row (AC 8).
    ///
    /// Spec: specs/sync-reconciliation.md § "Peer Path Safety" (DOC-KEY-010)
    #[test]
    fn case_collisions_alias_the_newcomer_and_list_a_compat_row() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut index = NameMapIndex::default();
        let outcome = apply_batch_with_policy(
            dir.path(),
            vec![create("A.txt", "h1", 1), create("a.txt", "h2", 2)],
            &mut index,
            case_insensitive(),
        );
        for r in &outcome.results {
            assert!(
                matches!(r.kind, FsApplyResultKind::Success { .. }),
                "unexpected result: {:?}",
                r.kind
            );
        }
        assert_eq!(read(dir.path(), "A.txt"), Some(b"payload".to_vec()));
        assert_eq!(
            read(dir.path(), "a\u{F000} (case conflict 1).txt"),
            Some(b"payload".to_vec())
        );
        assert_eq!(
            LocalNamePolicy::display_local("a\u{F000} (case conflict 1).txt".as_bytes()),
            "a (case conflict 1).txt"
        );
        assert_eq!(outcome.compat_entries.len(), 1);
        assert_eq!(
            outcome.compat_entries[0].reason,
            NameMappingReason::CaseCollision
        );
        assert_eq!(outcome.compat_entries[0].wire_path, b"a.txt".to_vec());
    }

    /// A real source name equal to an existing alias's display name gets its
    /// own distinct local name; the alias keeps its mapping and an
    /// `AliasNameCollision` row is listed (AC 10).
    ///
    /// Spec: specs/sync-reconciliation.md § "Peer Path Safety" (DOC-KEY-011)
    #[test]
    fn real_names_never_claim_an_alias_name() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut index = NameMapIndex::default();
        apply_batch_with_policy(
            dir.path(),
            vec![create("A.txt", "h1", 1), create("a.txt", "h2", 2)],
            &mut index,
            case_insensitive(),
        );

        let outcome = apply_batch_with_policy(
            dir.path(),
            vec![create("a (case conflict 1).txt", "h3", 3)],
            &mut index,
            case_insensitive(),
        );
        assert!(matches!(
            outcome.results[0].kind,
            FsApplyResultKind::Success { .. }
        ));
        assert_eq!(
            read(dir.path(), "a (case conflict 1).txt"),
            Some(b"payload".to_vec()),
            "the new real name materializes under its own distinct local name"
        );
        assert_eq!(
            read(dir.path(), "a\u{F000} (case conflict 1).txt"),
            Some(b"payload".to_vec()),
            "the pre-existing alias keeps its target"
        );
        assert!(
            outcome
                .compat_entries
                .iter()
                .any(|e| e.reason == NameMappingReason::AliasNameCollision),
            "an AliasNameCollision row is recorded: {:?}",
            outcome.compat_entries
        );
    }

    /// Deleting an aliased wire path removes the alias file, not a name the
    /// alias stands for.
    ///
    /// Spec: specs/sync-reconciliation.md § "Peer Path Safety" (DOC-KEY-012)
    #[test]
    fn deletes_resolve_through_the_name_map() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut index = NameMapIndex::default();
        apply_batch_with_policy(
            dir.path(),
            vec![create("A.txt", "h1", 1), create("a.txt", "h2", 2)],
            &mut index,
            case_insensitive(),
        );
        let outcome = apply_batch_with_policy(
            dir.path(),
            vec![delete("a.txt")],
            &mut index,
            case_insensitive(),
        );
        assert!(matches!(
            outcome.results[0].kind,
            FsApplyResultKind::DeleteSuccess
        ));
        assert_eq!(read(dir.path(), "a\u{F000} (case conflict 1).txt"), None);
        assert_eq!(read(dir.path(), "A.txt"), Some(b"payload".to_vec()));
    }

    /// Rename moves the file and keeps its content: the wire `Rename` action
    /// exists to avoid re-downloading unchanged content. The batch bytes are
    /// only written through the fallback when the rename itself fails.
    ///
    /// Spec: specs/sync-reconciliation.md § "Peer Path Safety" (DOC-KEY-007)
    #[test]
    fn rename_writes_new_path_and_removes_old() {
        let dir = tempfile::tempdir().expect("tempdir");
        apply(dir.path(), vec![create("old.txt", "h", 1)]);
        let results = apply(dir.path(), vec![rename("old.txt", "new.txt")]);
        assert!(matches!(results[0].kind, FsApplyResultKind::Success { .. }));
        assert_eq!(read(dir.path(), "new.txt"), Some(b"payload".to_vec()));
        assert_eq!(read(dir.path(), "old.txt"), None);
    }

    /// A rename whose destination parent is missing falls back to
    /// write-then-delete after creating the destination directory.
    ///
    /// Spec: specs/sync-reconciliation.md § "Peer Path Safety" (DOC-KEY-007)
    #[test]
    fn rename_falls_back_to_write_and_delete_when_rename_fails() {
        let dir = tempfile::tempdir().expect("tempdir");
        apply(dir.path(), vec![create("old.txt", "h", 1)]);
        let results = apply(dir.path(), vec![rename("old.txt", "dir2/moved.txt")]);
        assert!(matches!(results[0].kind, FsApplyResultKind::Success { .. }));
        assert_eq!(read(dir.path(), "dir2/moved.txt"), Some(b"moved".to_vec()));
        assert_eq!(read(dir.path(), "old.txt"), None);
    }

    /// A rename never touches other files, even with a "startling" name.
    ///
    /// Spec: specs/sync-reconciliation.md § "Peer Path Safety" (DOC-KEY-007)
    #[test]
    fn startling_renames_do_not_touch_other_files() {
        let dir = tempfile::tempdir().expect("tempdir");
        apply(
            dir.path(),
            vec![create("evil", "h", 1), create("safe.txt", "h", 1)],
        );
        let results = apply(dir.path(), vec![rename("evil", "evil2")]);
        assert!(matches!(results[0].kind, FsApplyResultKind::Success { .. }));
        assert_eq!(read(dir.path(), "safe.txt"), Some(b"payload".to_vec()));
    }

    /// The apply layer materializes the 0-byte null sentinel only at the wire
    /// layer: it writes exactly the bytes it is given.
    ///
    /// Spec: specs/sync-reconciliation.md § "Peer Path Safety" (DOC-KEY-002)
    #[test]
    fn zero_byte_download_applies_null_sentinel_only_at_the_wire_layer() {
        let dir = tempfile::tempdir().expect("tempdir");
        let work = FsApplyWork {
            action: ReconciliationAction::Create {
                relative_path: "empty.txt".to_string(),
                content_hash: "h".to_string(),
                last_seen_revision: 1.to_string(),
            },
            content: staged(b"\x00"),
        };
        let results = apply(dir.path(), vec![work]);
        assert!(matches!(results[0].kind, FsApplyResultKind::Success { .. }));
        assert_eq!(read(dir.path(), "empty.txt"), Some(vec![0u8]));
    }
}
