//! Wire-path resolution, atomic chunked writes, and fold-collision aliasing.

use crate::sync::name_map::{CompatEntry, NameMapIndex, resolve_wire_path};
use crate::sync::name_policy::{LocalNamePolicy, NameMappingReason};
use crate::sync::safe_path::SafeRelativePath;
use crate::sync::safe_root::{ContainmentError, LocalRelPath, SafeRoot, WriteMode};

use super::FsApplyContent;
use super::outcome::Failure;

pub(super) fn resolve(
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

/// Write `content` to an already-resolved local path.
///
/// A blob source is rewound before each pass, so the caller may retry the write
/// (a `CreateNew` under a case-fold collision) without buffering the file.
pub(super) fn write_content(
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

pub(super) fn write_mapped(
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
            // when a distinct name blocks it, otherwise refuse to overwrite.
            let parent = local.parent().unwrap_or_default();
            let mut taken = root.list_dir(&parent)?;
            taken.extend(index.claimed_children(&parent));
            let name = local.file_name().to_vec();
            let blocking = taken
                .iter()
                .find(|other| **other != name && policy.fold(other) == policy.fold(&name));
            let Some(blocking) = blocking else {
                // The occupant carries the byte-identical name. A directory
                // keeps the write-failure path; anything else is a local file
                // created inside the discovery→apply window — the plan never
                // saw it, so overwriting is never the fallback (SPACE-001).
                if root.is_dir(&local)? {
                    return write_content(root, &local, content, WriteMode::Replace)
                        .map_err(Failure::from);
                }
                return Err(Failure::LocalPathBlocked(format!(
                    "Local-only file blocks incoming shared path: {relative_path}"
                )));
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
