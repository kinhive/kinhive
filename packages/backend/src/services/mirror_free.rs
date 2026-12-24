//! Free a mirrored path from disk without dropping it from the selection, and
//! bring it back.
//!
//! Freeing is a local disk decision: the projection row keeps its content hash
//! and revision under [`PathKind::Freed`], the Space's blob store is untouched,
//! and the path stays part of the selection. Restoring flips the row back to
//! `Mirrored` and materializes the current version, which costs no network
//! fetch while the blob is still in this node's store.
//!
//! A write-capable share is refused: its watcher watches the same root the read
//! path mirrors into, and its full scan treats "tracked but not on disk" as
//! removed, so freeing a path there would delete it for the owner and every
//! member instead of reclaiming local disk. [`WatcherManager::has_watcher`] is
//! the discriminator — `start_bidirectional_sync` persists the read-mirror root
//! too, so the root's presence says nothing about capability.
//!
//! Spec: specs/sync-reconciliation.md § "Freeing a Mirrored Path" (SYNC-017)

use std::path::Path;
use std::str::FromStr;

use iroh_docs::store::Query;

use crate::AppState;
use crate::error::AppError;
use crate::mirror_state::PathKind;
use crate::sync::safe_root::{ContainmentError, LocalRelPath, SafeRoot, WriteMode};
use crate::sync::{NameMapIndex, SafeRelativePath, resolve_wire_path};

/// Bytes this call removed from disk, and whether the content blob is still
/// stored here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Freed {
    pub freed_bytes: u64,
    pub blob_retained: bool,
    /// Whether the row was already `Freed` before the call.
    pub already_freed: bool,
}

/// Bytes this call wrote back, and whether a provider had to be contacted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Restored {
    pub restored_bytes: u64,
    pub fetched_from_network: bool,
    /// Whether the row was already `Mirrored` before the call.
    pub already_mirrored: bool,
}

/// Remove the mirrored file at `relative_path` from the share's mirror root and
/// mark the path freed.
///
/// Idempotent: a path that is not mirrored, or whose file is already gone,
/// answers with zero bytes freed and records no conflict.
pub async fn free_path(
    state: &AppState,
    share_id: &str,
    relative_path: &str,
) -> Result<Freed, AppError> {
    let root = mirror_root(state, share_id).await?;
    refuse_write_capable_share(state, share_id).await?;
    let wire = parse_wire(relative_path)?;
    // A v2 pass rechecks the row under this lock before each write, so it does
    // not bring the file back.
    let _mirror = if state.space_v2.knows(share_id) {
        Some(state.space_v2.lock_mirror(share_id).await)
    } else {
        None
    };

    let entry = state
        .mirror_state
        .get_entry(share_id, relative_path)
        .await
        .map_err(|e| AppError::internal(format!("failed to read the mirror projection: {e}")))?;

    let has_row = entry.is_some();
    let (hash, revision, already_freed) = match entry {
        Some(entry) => (
            entry.content_hash,
            entry.last_seen_revision,
            entry.path_kind == PathKind::Freed,
        ),
        // A path this node holds no row for: nothing to free, nothing to mark.
        // The next cycle plans it from the document like any other path.
        None => (None, None, false),
    };

    let freed_bytes = if already_freed {
        0
    } else {
        remove_mirrored_file(state, share_id, &root, &wire).await?
    };

    if has_row && !already_freed {
        state
            .mirror_state
            .upsert_entry(
                share_id,
                relative_path,
                PathKind::Freed,
                hash.as_deref(),
                revision.as_deref(),
            )
            .await
            .map_err(|e| AppError::internal(format!("failed to mark the path freed: {e}")))?;
    }

    let blob_retained = match hash.as_deref() {
        Some(hash) => blob_is_stored(state, hash).await,
        None => false,
    };

    Ok(Freed {
        freed_bytes,
        blob_retained,
        already_freed,
    })
}

/// Materialize a freed path again and flip its row back to `Mirrored`.
///
/// The content comes from the document's current version, so a path the owner
/// updated while it was freed restores to that version. The fetch is a local
/// store hit unless the blob is no longer here.
pub async fn restore_path(
    state: &AppState,
    share_id: &str,
    relative_path: &str,
) -> Result<Restored, AppError> {
    let root = mirror_root(state, share_id).await?;
    let wire = parse_wire(relative_path)?;

    let entry = state
        .mirror_state
        .get_entry(share_id, relative_path)
        .await
        .map_err(|e| AppError::internal(format!("failed to read the mirror projection: {e}")))?
        .ok_or_else(|| {
            AppError::not_found(format!(
                "'{relative_path}' is not part of this Space's manifest on this node"
            ))
        })?;

    if entry.path_kind == PathKind::Mirrored {
        return Ok(Restored {
            restored_bytes: 0,
            fetched_from_network: false,
            already_mirrored: true,
        });
    }

    if !crate::fs::is_writable_root(&root) {
        return Err(AppError::conflict(format!(
            "share root {} is not writable by this process; the path cannot be materialized there",
            root.display()
        )));
    }

    if state.space_v2.knows(share_id) {
        let written = crate::services::space_v2::SpaceV2Service::materialize_entry(
            state,
            share_id,
            relative_path,
        )
        .await
        .map_err(|e| {
            let message = format!("failed to restore '{relative_path}': {e:#}");
            if e.is::<crate::services::space_v2::materialize::Refused>() {
                AppError::conflict(message)
            } else {
                AppError::internal(message)
            }
        })?
        .ok_or_else(|| {
            AppError::conflict(format!(
                "the owner no longer shares '{relative_path}'; there is nothing to restore"
            ))
        })?;
        return Ok(Restored {
            restored_bytes: written.size,
            fetched_from_network: written.fetched,
            already_mirrored: false,
        });
    }

    let space_id = crate::domain::space::SpaceId::from_str(share_id)
        .map_err(|e| AppError::bad_request(format!("invalid share id: {e}")))?;
    let doc = state
        .docs
        .open(crate::doc_keys::namespace_from_space_id(space_id))
        .await
        .map_err(|e| AppError::internal(format!("failed to open the Space document: {e}")))?
        .ok_or_else(|| AppError::internal("Space document not found".to_string()))?;

    let file_entry = doc
        .get_one(Query::single_latest_per_key().key_exact(crate::doc_keys::file_key(relative_path)))
        .await
        .map_err(|e| AppError::internal(format!("failed to query the Space document: {e}")))?
        .ok_or_else(|| {
            AppError::conflict(format!(
                "the owner no longer shares '{relative_path}'; there is nothing to restore"
            ))
        })?;
    let content_hash = file_entry.content_hash().to_string();
    let last_seen_revision = file_entry.timestamp().to_string();
    let size = meta_file_size(state, &doc, relative_path).await;

    let content = match size {
        Some(0) => (crate::sync::FsApplyContent::Empty, false),
        _ => {
            let (blob, contacted_provider) =
                crate::sync::multi_source_download::fetch_blob_multi_source(
                    state,
                    share_id,
                    &content_hash,
                )
                .await
                .map_err(|e| {
                    AppError::internal(format!(
                        "failed to fetch the content of '{relative_path}': {e:#}"
                    ))
                })?;
            (
                crate::sync::FsApplyContent::Blob(Box::new(blob)),
                contacted_provider,
            )
        }
    };
    let fetched_from_network = content.1;
    let content = content.0;

    let (local, entries) = resolve_local(state, share_id, &root, &wire).await?;
    for entry in &entries {
        state
            .mirror_state
            .upsert_name_map(share_id, entry)
            .await
            .map_err(|e| AppError::internal(format!("failed to record a name-map row: {e}")))?;
    }

    let restored_bytes = write_materialized(root.clone(), local, content).await?;

    state
        .mirror_state
        .upsert_entry(
            share_id,
            relative_path,
            PathKind::Mirrored,
            Some(&content_hash),
            Some(&last_seen_revision),
        )
        .await
        .map_err(|e| AppError::internal(format!("failed to mark the path mirrored: {e}")))?;

    Ok(Restored {
        restored_bytes,
        fetched_from_network,
        already_mirrored: false,
    })
}

/// Resolve the share's mirror root, refusing a Space that has none.
async fn mirror_root(state: &AppState, share_id: &str) -> Result<std::path::PathBuf, AppError> {
    match state.mirror_state.get_read_mirror_root(share_id).await {
        Ok(Some(root)) => Ok(std::path::PathBuf::from(root)),
        Ok(None) => Err(AppError::not_found(
            "this Space has no local mirror root; only a joined Space holds a mirror",
        )),
        Err(err) => Err(AppError::internal(format!(
            "failed to resolve the mirror root: {err}"
        ))),
    }
}

/// Refuse a share whose root is watched: freeing there would publish a
/// tombstone for the path instead of reclaiming local disk.
async fn refuse_write_capable_share(state: &AppState, share_id: &str) -> Result<(), AppError> {
    let Ok(space_id) = crate::domain::space::SpaceId::from_str(share_id) else {
        return Ok(());
    };
    if state.watchers.has_watcher(&space_id).await {
        return Err(AppError::conflict(
            "this Space is write-capable on this node: its watcher publishes a tombstone for a \
             path that disappears from the root, which would delete the file for the owner and \
             every member. Freeing a path is available on a read mirror only.",
        ));
    }
    Ok(())
}

fn parse_wire(relative_path: &str) -> Result<SafeRelativePath, AppError> {
    SafeRelativePath::parse(relative_path.as_bytes())
        .map_err(|e| AppError::bad_request(format!("unsafe path '{relative_path}': {e}")))
}

/// Resolve the wire path to its local name through the share's name map, so a
/// case-fold alias is honoured rather than guessed.
async fn resolve_local(
    state: &AppState,
    share_id: &str,
    root: &Path,
    wire: &SafeRelativePath,
) -> Result<(LocalRelPath, Vec<crate::sync::CompatEntry>), AppError> {
    let rows = state
        .mirror_state
        .list_name_map(share_id)
        .await
        .map_err(|e| AppError::internal(format!("failed to load the name map: {e}")))?;
    let mut index = NameMapIndex::from_rows(rows);
    let policy = state
        .mirror_state
        .local_name_policy_for_root(share_id, root);
    let safe_root = SafeRoot::new(root)
        .map_err(|e| AppError::internal(format!("failed to open the mirror root: {e}")))?;
    let resolved = resolve_wire_path(&policy, &mut index, wire, |parent| {
        safe_root.list_dir(parent)
    })
    .map_err(|e| AppError::internal(format!("failed to resolve the local name: {e}")))?;
    Ok((resolved.local, resolved.entries))
}

/// Remove the mirrored file, answering how many bytes that reclaimed.
///
/// A file that is already gone is not an error: freeing is idempotent.
async fn remove_mirrored_file(
    state: &AppState,
    share_id: &str,
    root: &Path,
    wire: &SafeRelativePath,
) -> Result<u64, AppError> {
    let (local, entries) = resolve_local(state, share_id, root, wire).await?;
    for entry in &entries {
        state
            .mirror_state
            .upsert_name_map(share_id, entry)
            .await
            .map_err(|e| AppError::internal(format!("failed to record a name-map row: {e}")))?;
    }

    let canonical_root = root.to_path_buf();
    tokio::task::spawn_blocking(move || {
        let root = SafeRoot::new(&canonical_root).map_err(ContainmentError::Io)?;
        let size = std::fs::symlink_metadata(root.canonical().join(local.to_path()))
            .map(|meta| meta.len())
            .unwrap_or(0);
        match root.remove_file(&local) {
            Ok(()) => Ok(size),
            Err(ContainmentError::Io(err)) if err.kind() == std::io::ErrorKind::NotFound => Ok(0),
            Err(err) => Err(err),
        }
    })
    .await
    .map_err(|e| AppError::internal(format!("failed to join the file removal: {e}")))?
    .map_err(|e| AppError::internal(format!("failed to remove the mirrored file: {e}")))
}

/// Write the restored content through the root's directory handles.
///
/// Reading a chunk blocks the calling thread, so the write runs on the blocking
/// pool; the root is re-anchored there because its directory handle is not
/// shared across threads.
async fn write_materialized(
    root: std::path::PathBuf,
    local: LocalRelPath,
    content: crate::sync::FsApplyContent,
) -> Result<u64, AppError> {
    if let Some(parent) = local.parent() {
        let canonical_root = root.clone();
        tokio::task::spawn_blocking(move || {
            let root = SafeRoot::new(&canonical_root).map_err(ContainmentError::Io)?;
            root.ensure_dir_all(&parent)
        })
        .await
        .map_err(|e| AppError::internal(format!("failed to join the directory creation: {e}")))?
        .map_err(|e| AppError::internal(format!("failed to create the parent directories: {e}")))?;
    }

    let written = match &content {
        crate::sync::FsApplyContent::Empty => 0,
        crate::sync::FsApplyContent::Blob(blob) => blob.expected_len(),
        crate::sync::FsApplyContent::None => {
            return Err(AppError::internal(
                "restore computed no content for the path".to_string(),
            ));
        }
    };

    tokio::task::spawn_blocking(move || {
        let root = SafeRoot::new(&root).map_err(ContainmentError::Io)?;
        match content {
            crate::sync::FsApplyContent::Empty => {
                root.write_atomic(&local, &[], WriteMode::Replace)
            }
            crate::sync::FsApplyContent::Blob(mut blob) => {
                root.write_atomic_from_chunks(&local, blob.as_mut(), WriteMode::Replace)
            }
            crate::sync::FsApplyContent::None => Ok(()),
        }
    })
    .await
    .map_err(|e| AppError::internal(format!("failed to join the file write: {e}")))?
    .map_err(|e| AppError::internal(format!("failed to write the restored file: {e}")))?;

    Ok(written)
}

/// Whether this node's blob store still holds `content_hash` in full.
async fn blob_is_stored(state: &AppState, content_hash: &str) -> bool {
    let Ok(hash) = content_hash.parse::<iroh_blobs::Hash>() else {
        return false;
    };
    matches!(
        state.blobs.status(hash).await,
        Ok(iroh_blobs::api::proto::BlobStatus::Complete { .. })
    )
}

/// The truthful file size of a document entry, from its `meta:file:` record.
///
/// iroh-blobs stores a one-byte sentinel for a zero-byte file, so the blob's own
/// length cannot answer this: the metadata record can.
async fn meta_file_size(
    state: &AppState,
    doc: &iroh_docs::api::Doc,
    relative_path: &str,
) -> Option<u64> {
    let entry = doc
        .get_one(
            Query::single_latest_per_key().key_exact(crate::doc_keys::meta_file_key(relative_path)),
        )
        .await
        .ok()??;
    let raw = state.blobs.get_bytes(entry.content_hash()).await.ok()?;
    let value = serde_json::from_slice::<serde_json::Value>(&raw).ok()?;
    value["size"].as_u64()
}

/// Human-readable statement of what a free call did.
///
/// Worded as a per-node consequence: a read mirror serves no content unless it
/// activates serving, so the retained blob is a local fetch cache rather than a
/// guarantee that other peers can fetch it from here.
pub fn free_note(freed_bytes: u64, blob_retained: bool) -> String {
    let size = human_bytes(freed_bytes);
    if blob_retained {
        format!(
            "Freed {size} from disk. The content blob stays in this node's store, so restoring the \
             path costs no network fetch while it is there. A read mirror serves no content unless \
             it activates serving, so that copy is a local cache, not a guarantee to other peers."
        )
    } else {
        format!(
            "Freed {size} from disk. No content blob for this path is stored on this node, so a \
             restore fetches it from a provider."
        )
    }
}

fn human_bytes(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KiB", "MiB", "GiB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

#[cfg(test)]
mod tests {
    use super::{free_note, human_bytes};

    #[test]
    fn human_bytes_scales_to_the_unit_that_reads_best() {
        assert_eq!(human_bytes(0), "0 B");
        assert_eq!(human_bytes(999), "999 B");
        assert_eq!(human_bytes(1536), "1.5 KiB");
        assert_eq!(human_bytes(5 * 1024 * 1024), "5.0 MiB");
    }

    /// The note never claims a protocol guarantee: it names the blob as a local
    /// cache and ties its retention to this node, not to the Space.
    #[test]
    fn the_free_note_states_the_disk_result_and_the_local_cache() {
        let note = free_note(2 * 1024 * 1024, true);
        assert!(note.contains("Freed 2.0 MiB from disk"), "{note}");
        assert!(note.contains("stays in this node's store"), "{note}");
        assert!(
            note.contains("serves no content unless it activates serving"),
            "{note}"
        );
        assert!(note.contains("local cache"), "{note}");

        let absent = free_note(0, false);
        assert!(absent.contains("Freed 0 B from disk"), "{absent}");
        assert!(absent.contains("fetches it from a provider"), "{absent}");
    }
}
