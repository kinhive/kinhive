//! Filesystem application of reconciliation plans.
//!
//! Every operation is bound to the mirror root's directory handles via
//! [`SafeRoot`]: symlinks at or inside the target are refused, and writes land
//! as a fresh inode through a temporary file plus rename. Segments the OS
//! cannot store are mapped through [`LocalNamePolicy`] and the name map.
//!
//! Submodules:
//! - [`outcome`]: single-item driver (`apply_one`) and failure/containment
//!   classification (`Failure`).
//! - [`dispatch`]: per-[`ReconciliationAction`] execution (`apply_action`).
//! - [`write`]: wire-path resolution, atomic chunked writes, and race-safe
//!   fold-collision aliasing.
//!
//! See `specs/sync-reconciliation.md` for the containment and naming contract.

mod dispatch;
mod outcome;
mod write;

#[cfg(test)]
mod tests;

use std::path::Path;

use crate::mirror_state::PathKind;
use crate::reconciler::ReconciliationAction;
use crate::sync::name_map::{CompatEntry, NameMapIndex};
use crate::sync::name_policy::{LocalNamePolicy, NameMappingReason};
use crate::sync::safe_root::{ChunkSource, SafeRoot};

use outcome::{action_wire_path, apply_one};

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
    /// A local file occupies the create target under the byte-identical
    /// name — a race the plan could not see (SPACE-001). The local file is
    /// left untouched and the path is recorded as an
    /// `incoming_shared_path_blocked` conflict.
    LocalPathBlocked {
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
