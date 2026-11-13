//! Per-[`ReconciliationAction`] dispatch against a [`SafeRoot`].

use crate::mirror_state::PathKind;
use crate::reconciler::ReconciliationAction;
use crate::sync::name_map::{CompatEntry, NameMapIndex};
use crate::sync::name_policy::LocalNamePolicy;
use crate::sync::safe_root::{ContainmentError, SafeRoot, WriteMode};

use super::outcome::Failure;
use super::write::{resolve, write_content, write_mapped};
use super::{FsApplyContent, FsApplyResultKind};

pub(super) fn apply_action(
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
        ReconciliationAction::MarkFreed {
            content_hash,
            last_seen_revision,
            ..
        } => Ok(FsApplyResultKind::Success {
            path_kind: PathKind::Freed,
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
