//! Outcome classification for single reconciliation actions.
//!
//! Translates containment and filesystem errors into [`FsApplyResultKind`]
//! outcomes (`Error` vs `NotMaterialized` with a [`NameMappingReason`]) and
//! ensures every `NotMaterialized` failure emits a compatibility row when path
//! resolution had not already recorded one.

use crate::reconciler::ReconciliationAction;
use crate::sync::name_map::{CompatEntry, NameMapIndex};
use crate::sync::name_policy::{LocalNamePolicy, NameMappingReason};
use crate::sync::safe_root::{ContainmentError, SafeRoot};

use super::dispatch::apply_action;
use super::{FsApplyContent, FsApplyResult, FsApplyResultKind};

pub(super) enum Failure {
    UnsafeWirePath(String),
    /// A local file sits at the create target's byte-identical name: the
    /// shared path is blocked, never overwritten.
    LocalPathBlocked(String),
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

pub(super) fn action_wire_path(action: &ReconciliationAction) -> String {
    match action {
        ReconciliationAction::Create { relative_path, .. }
        | ReconciliationAction::Update { relative_path, .. }
        | ReconciliationAction::MarkAvailable { relative_path, .. }
        | ReconciliationAction::MarkFreed { relative_path, .. }
        | ReconciliationAction::Forget { relative_path }
        | ReconciliationAction::Delete { relative_path } => relative_path.clone(),
        ReconciliationAction::Rename { to_path, .. } => to_path.clone(),
    }
}

pub(super) fn apply_one(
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
                Failure::LocalPathBlocked(message) => {
                    FsApplyResultKind::LocalPathBlocked { message }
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
