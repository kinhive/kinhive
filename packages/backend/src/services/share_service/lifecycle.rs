//! Space creation and removal, including storage release and materialized-file cleanup.

use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::Arc;

use super::sync_registration::start_bidirectional_sync;
use iroh_docs::api::DocsApi;

use crate::AppState;
use crate::activity::ActivityEventKind;
use crate::domain::sync_reducer::SyncEvent;
use crate::error::AppError;
use crate::store::event_emitter::sync_event;
use crate::store::event_emitter::{self, ticket_event};
use crate::sync::safe_root::{ContainmentError, LocalRelPath, SafeRoot};
use crate::ticket_policy::TicketStatus;

#[cfg(test)]
mod tests;

/// Result of creating a new share (space).
pub struct CreatedShare {
    pub id: crate::domain::space::SpaceId,
    pub name: String,
    pub created_at: String,
    pub root_path: Option<String>,
    /// Peers that received an edge for this Space from their creation-time default.
    pub auto_granted_peers: Vec<String>,
}

/// Create a new share (space): iroh doc + metadata + optional bidirectional sync.
pub async fn create_share(
    state: Arc<AppState>,
    name: String,
    root_path: Option<String>,
) -> Result<CreatedShare, AppError> {
    use crate::fs::{RootPathPurpose, validate_root_path};

    if let Some(ref path) = root_path {
        validate_root_path(PathBuf::from(path).as_path(), RootPathPurpose::ShareSource)
            .map_err(|err| AppError::bad_request(format!("invalid rootPath: {err}")))?;
    }

    if state.space_v2.creation_enabled() {
        return create_v2_share(state, name, root_path).await;
    }

    let doc = state
        .docs
        .create()
        .await
        .map_err(|e| AppError::internal(format!("failed to create doc: {e}")))?;

    // This node now holds a Space's signing material, so the control plane
    // serves `WindowRenew`.
    state
        .space_issuing
        .store(true, std::sync::atomic::Ordering::SeqCst);

    // Per-space author: generate a fresh AuthorId instead of using the node's
    // default, so that peers with access to multiple spaces cannot correlate
    // the same AuthorId across spaces.
    let author_id = state
        .docs
        .author_create()
        .await
        .map_err(|e| AppError::internal(format!("failed to create per-space author: {e}")))?;
    let share_id_str = doc.id().to_string();
    state
        .mirror_state
        .upsert_space_author(&share_id_str, &author_id.to_string())
        .await
        .map_err(|e| AppError::internal(format!("failed to persist space author: {e}")))?;

    let created_at = chrono::Utc::now().to_rfc3339();

    let name_hash = doc
        .set_bytes(
            author_id,
            crate::doc_keys::META_NAME,
            name.as_bytes().to_vec(),
        )
        .await
        .map_err(|e| AppError::internal(format!("failed to set name: {e}")))?;
    let created_at_hash = doc
        .set_bytes(
            author_id,
            crate::doc_keys::META_CREATED_AT,
            created_at.as_bytes().to_vec(),
        )
        .await
        .map_err(|e| AppError::internal(format!("failed to set createdAt: {e}")))?;

    // Metadata blobs are share-scoped under the deny-by-default blob auth
    // policy: peers need a grant for this share to fetch them.
    state
        .blob_share_index
        .register_batch(&[name_hash, created_at_hash], &share_id_str)
        .await;

    let space_id = crate::doc_keys::space_id_from_namespace(doc.id());

    if let Some(ref path) = root_path {
        start_bidirectional_sync(state.clone(), space_id, PathBuf::from(path), "shareCreate").await;
    }

    state
        .record_activity(
            ActivityEventKind::ShareCreated,
            format!("Created share {space_id}"),
            Some(space_id.to_string()),
            None,
            None,
        )
        .await;

    let auto_granted_peers =
        crate::services::trust_service::grant_new_space_defaults(&state, &space_id.to_string())
            .await?;

    Ok(CreatedShare {
        id: space_id,
        name,
        created_at,
        root_path,
        auto_granted_peers,
    })
}

/// Remove a Space: revoke all tickets/entitlements, stop the watcher, release
/// the node's own storage for the Space, and record activity.
///
/// The storage release is unconditional: the document is dropped, the
/// `mirror_state` rows and the joined ticket are deleted, and the Space's blob
/// hashes are staged for reclamation. `purge` adds the one step that touches
/// the user's files — deleting what a joined Space materialized. An owned
/// Space's source directory is never touched either way (SPACE-006).
pub async fn remove_share(
    state: &Arc<AppState>,
    share_id_str: &str,
    purge: bool,
) -> Result<(), AppError> {
    let share_id = crate::domain::space::SpaceId::from_str(share_id_str)
        .map_err(|_| AppError::bad_request("invalid share id"))?;

    if state.space_v2.is_v2(share_id_str) {
        return remove_v2_share(state, share_id, share_id_str, purge).await;
    }

    // Verify the share exists. `Doc` has no `Drop` impl, so this open registers
    // a handle that only `close_all_doc_handles` releases — the storage release
    // below closes every handle but the one `drop_doc` itself takes.
    state
        .docs
        .open(crate::doc_keys::namespace_from_space_id(share_id))
        .await
        .map_err(|e| {
            tracing::error!(error = %e, "failed to open doc for removal");
            AppError::not_found("share not found")
        })?
        .ok_or_else(|| AppError::not_found("share not found"))?;

    // The document is the only complete list of what the Space references, so
    // its hashes are captured before the document is dropped. A Space whose
    // manifest cannot be read is still removable — the bytes then stay, and the
    // log names them rather than letting a blind sweep run.
    match crate::services::blob_reclaim::capture_space_hashes(state, share_id_str).await {
        Ok(hashes) => {
            crate::services::blob_reclaim::stage(state, share_id_str, &hashes)
                .await
                .map_err(|e| {
                    AppError::internal(format!("failed to stage blob reclamation: {e}"))
                })?;
        }
        Err(err) => tracing::error!(
            share_id = %share_id_str,
            error = %err,
            "removal cannot enumerate the Space's content; its bytes stay in the store"
        ),
    }

    let revoked_ticket_ids: Vec<String> = state
        .ticket_store
        .list_projected_issued_tickets()
        .await
        .map_err(|e| AppError::internal(format!("ticket projection failed: {e}")))?
        .into_iter()
        .filter(|ticket| {
            ticket.share_id == share_id_str
                && matches!(ticket.status, TicketStatus::Pending | TicketStatus::Claimed)
        })
        .map(|ticket| ticket.id)
        .collect();

    let share_grants = state
        .ticket_store
        .projected_peer_grants_for_share(share_id_str)
        .await
        .map_err(|e| AppError::internal(format!("peer grant projection failed: {e}")))?;
    let mut whitelist_revoked_peers = std::collections::BTreeSet::new();
    for grant in &share_grants {
        let remaining = state
            .ticket_store
            .projected_peer_grants_for_node(&grant.node_id)
            .await
            .map_err(|e| AppError::internal(format!("peer grant lookup failed: {e}")))?;
        let has_other_grants = remaining
            .iter()
            .any(|existing| existing.share_id != share_id_str);
        if !has_other_grants {
            whitelist_revoked_peers.insert(grant.node_id.clone());
        }
    }

    let mut events = vec![
        sync_event(
            share_id_str,
            SyncEvent::WatcherStopped {
                share_id: share_id_str.to_owned(),
            },
        ),
        sync_event(
            share_id_str,
            SyncEvent::AllStopped {
                share_id: share_id_str.to_owned(),
            },
        ),
    ];
    for ticket_id in &revoked_ticket_ids {
        events.push(ticket_event(
            ticket_id,
            crate::domain::ticket_reducer::TicketEvent::Revoked,
        ));
    }

    let removal = crate::services::revocation_service::GrantRemoval {
        grants: share_grants
            .iter()
            .map(|grant| crate::services::revocation_service::RevokedGrant {
                node_id: grant.node_id.clone(),
                share_id: grant.share_id.clone(),
            })
            .collect(),
        stopped_shares: [share_id_str.to_owned()].into(),
        fully_revoked_peers: std::collections::BTreeSet::new(),
        whitelist_lost_peers: whitelist_revoked_peers,
    };

    crate::services::revocation_service::revoke_grants(state, &removal, events).await?;

    // Stop the watcher for this share
    state.watchers.stop_watcher(&share_id).await;

    // Clean up blob share index for this share
    state.blob_share_index.deregister_share(share_id_str).await;

    // Remove content providers for this share
    state.content_providers.remove_space(share_id_str).await;

    if purge {
        remove_materialized_mirror(state, share_id_str).await?;
    }
    release_share_storage(state, share_id, share_id_str).await?;

    // Record activity event
    state
        .record_activity(
            ActivityEventKind::ShareRemoved,
            format!(
                "{} share {share_id_str}",
                if purge { "Purged" } else { "Removed" }
            ),
            Some(share_id_str.to_owned()),
            None,
            None,
        )
        .await;

    Ok(())
}

/// Creates an owned v2 Space: no `iroh-docs` namespace exists for it.
async fn create_v2_share(
    state: Arc<AppState>,
    name: String,
    root_path: Option<String>,
) -> Result<CreatedShare, AppError> {
    let created =
        crate::services::space_v2::SpaceV2Service::create_space(&state, &name, root_path.clone())
            .await
            .map_err(|e| AppError::internal(format!("failed to create v2 space: {e}")))?;
    let space_id = crate::domain::space::SpaceId::from_bytes(created.space_id.to_bytes());

    // Creation signs an empty genesis snapshot; a root with files is
    // published by sequencing it right away (one head for the initial state).
    if let Some(root) = root_path.as_deref() {
        let root = Path::new(root);
        if root.is_dir() {
            let mut files = Vec::new();
            collect_snapshot_files(root, root, &mut files)
                .map_err(|e| AppError::internal(format!("failed to read the space root: {e}")))?;
            if !files.is_empty() {
                crate::services::space_v2::SpaceV2Service::sequence_snapshot(
                    &state,
                    &space_id.to_string(),
                    &files,
                    crate::services::window_service::now_secs(),
                )
                .await
                .map_err(|e| {
                    AppError::internal(format!("failed to publish the initial snapshot: {e}"))
                })?;
            }
        }
    }

    state
        .record_activity(
            ActivityEventKind::ShareCreated,
            format!("Created share {space_id}"),
            Some(space_id.to_string()),
            None,
            None,
        )
        .await;
    let auto_granted_peers =
        crate::services::trust_service::grant_new_space_defaults(&state, &space_id.to_string())
            .await?;
    Ok(CreatedShare {
        id: space_id,
        name,
        created_at: created.created_at,
        root_path,
        auto_granted_peers,
    })
}

/// Removes an owned v2 Space: its grants are revoked in one batch, its
/// holders' state is dropped and `purge` destroys every key (crypto-shredding).
async fn remove_v2_share(
    state: &Arc<AppState>,
    share_id: crate::domain::space::SpaceId,
    share_id_str: &str,
    purge: bool,
) -> Result<(), AppError> {
    let revoked_ticket_ids: Vec<String> = state
        .ticket_store
        .list_projected_issued_tickets()
        .await
        .map_err(|e| AppError::internal(format!("ticket projection failed: {e}")))?
        .into_iter()
        .filter(|ticket| {
            ticket.share_id == share_id_str
                && matches!(ticket.status, TicketStatus::Pending | TicketStatus::Claimed)
        })
        .map(|ticket| ticket.id)
        .collect();
    let share_grants = state
        .ticket_store
        .projected_peer_grants_for_share(share_id_str)
        .await
        .map_err(|e| AppError::internal(format!("peer grant projection failed: {e}")))?;
    let mut whitelist_revoked_peers = std::collections::BTreeSet::new();
    for grant in &share_grants {
        let remaining = state
            .ticket_store
            .projected_peer_grants_for_node(&grant.node_id)
            .await
            .map_err(|e| AppError::internal(format!("peer grant lookup failed: {e}")))?;
        if !remaining
            .iter()
            .any(|existing| existing.share_id != share_id_str)
        {
            whitelist_revoked_peers.insert(grant.node_id.clone());
        }
    }
    let mut events = vec![
        event_emitter::sync_event(
            share_id_str,
            SyncEvent::WatcherStopped {
                share_id: share_id_str.to_owned(),
            },
        ),
        event_emitter::sync_event(
            share_id_str,
            SyncEvent::AllStopped {
                share_id: share_id_str.to_owned(),
            },
        ),
    ];
    for ticket_id in &revoked_ticket_ids {
        events.push(event_emitter::ticket_event(
            ticket_id,
            crate::domain::ticket_reducer::TicketEvent::Revoked,
        ));
    }
    let removal = crate::services::revocation_service::GrantRemoval {
        grants: share_grants
            .iter()
            .map(|grant| crate::services::revocation_service::RevokedGrant {
                node_id: grant.node_id.clone(),
                share_id: grant.share_id.clone(),
            })
            .collect(),
        stopped_shares: [share_id_str.to_owned()].into(),
        fully_revoked_peers: std::collections::BTreeSet::new(),
        whitelist_lost_peers: whitelist_revoked_peers,
    };
    crate::services::revocation_service::revoke_grants(state, &removal, events).await?;
    let was_owner = state.space_v2.is_owner(share_id_str);
    // Capture every hash the Space references and stage it for reclaim, then
    // drop the service entry so the live set no longer protects it (SPACE-009).
    let mut reclaim: Vec<[u8; 32]> = Vec::new();
    if let Some(space) = state.space_v2.space(share_id_str) {
        for set in space.runtime.page_sets.values() {
            reclaim.extend(set.content_refs.iter().copied());
            for page in &set.pages {
                reclaim.push(page.hash);
            }
        }
        for head in space
            .state
            .heads
            .iter()
            .chain(space.runtime.held_head.iter())
        {
            reclaim.push(head.body().root);
        }
        for (_epoch, blob_hex) in &space.state.envelope_sets {
            if let Ok(bytes) = hex::decode(blob_hex)
                && bytes.len() == 32
            {
                let mut hash = [0u8; 32];
                hash.copy_from_slice(&bytes);
                reclaim.push(hash);
            }
        }
        for entry in space.runtime.entries.values() {
            for reference in entry.live_refs() {
                reclaim.push(reference.hash);
            }
        }
    }
    reclaim.sort();
    reclaim.dedup();
    if !reclaim.is_empty() {
        state
            .space_v2
            .stage_release(state, share_id_str, &reclaim)
            .await
            .map_err(|e| AppError::internal(format!("failed to stage v2 reclaim: {e}")))?;
    }
    if purge {
        if !was_owner {
            remove_materialized_mirror(state, share_id_str).await?;
        }
        state
            .space_v2
            .purge(share_id_str)
            .await
            .map_err(|e| AppError::internal(format!("failed to purge v2 space: {e}")))?;
    }
    state.space_v2.forget(share_id_str);
    state.watchers.stop_watcher(&share_id).await;
    state.blob_share_index.deregister_share(share_id_str).await;
    state.content_providers.remove_space(share_id_str).await;
    state
        .mirror_state
        .purge_share(share_id_str)
        .await
        .map_err(|e| AppError::internal(format!("failed to release share storage: {e}")))?;
    state
        .ticket_store
        .delete_joined_for_share(share_id_str)
        .await
        .map_err(|e| AppError::internal(format!("failed to release share storage: {e}")))?;
    state
        .record_activity(
            ActivityEventKind::ShareRemoved,
            format!(
                "{} share {share_id_str}",
                if purge { "Purged" } else { "Removed" }
            ),
            Some(share_id_str.to_owned()),
            None,
            None,
        )
        .await;
    Ok(())
}

/// Deletes the files a joined Space materialized. Only `purge` reaches this:
/// an owned Space's source directory is never touched (SPACE-006), and a
/// removal without `purge` leaves the user's files alone (SPACE-005).
///
/// Runs before [`release_share_storage`], which deletes the rows naming the
/// files and the mirror root.
async fn remove_materialized_mirror(state: &AppState, share_id_str: &str) -> Result<(), AppError> {
    let internal = |what: &str, e: &dyn std::fmt::Display| {
        AppError::internal(format!("failed to purge share: {what}: {e}"))
    };

    let joined = state
        .ticket_store
        .list_joined()
        .await
        .map_err(|e| internal("list joined tickets", &e))?
        .into_iter()
        .filter(|row| row.share_id == share_id_str)
        .collect::<Vec<_>>();

    if joined.is_empty() {
        return Ok(());
    }

    let root = match state.mirror_state.get_read_mirror_root(share_id_str).await {
        Ok(Some(root)) => Some(root),
        _ => joined.iter().find_map(|row| row.root_path.clone()),
    };
    let Some(root) = root else {
        return Ok(());
    };
    let mirrored = state
        .mirror_state
        .list_mirrored_entries_sorted(share_id_str)
        .await
        .map_err(|e| internal("list mirrored entries", &e))?;
    let relative_paths: Vec<String> = mirrored.into_iter().map(|e| e.relative_path).collect();
    remove_materialized_files(PathBuf::from(root), relative_paths)
        .await
        .map_err(|e| internal("remove materialized directory", &e))?;
    Ok(())
}

/// Releases the node's own storage for a removed Space: its SQL rows, its
/// joined ticket and the document itself. The blob bytes go through the staged
/// reclamation [`remove_share`] set up, not here.
///
/// The removal marker written by [`remove_share`] keeps the namespace dead
/// across restarts even if a step here fails; a retry is idempotent.
async fn release_share_storage(
    state: &AppState,
    share_id: crate::domain::space::SpaceId,
    share_id_str: &str,
) -> Result<(), AppError> {
    let internal = |what: &str, e: &dyn std::fmt::Display| {
        AppError::internal(format!("failed to release share storage: {what}: {e}"))
    };

    state
        .mirror_state
        .purge_share(share_id_str)
        .await
        .map_err(|e| internal("delete mirror state", &e))?;
    state
        .ticket_store
        .delete_joined_for_share(share_id_str)
        .await
        .map_err(|e| internal("delete joined ticket", &e))?;

    let namespace_id = crate::doc_keys::namespace_from_space_id(share_id);
    close_all_doc_handles(&state.docs, namespace_id)
        .await
        .map_err(|e| internal("close document handles", &e))?;
    state
        .docs
        .drop_doc(namespace_id)
        .await
        .map_err(|e| internal("drop document", &e))?;
    Ok(())
}

/// `drop_doc` refuses a replica held open by more than one handle, and the
/// docs engine counts one handle per `open` call that was never closed. Closes
/// all but the handle `drop_doc` itself releases.
async fn close_all_doc_handles(
    docs: &DocsApi,
    share_id: iroh_docs::NamespaceId,
) -> anyhow::Result<()> {
    let Some(doc) = docs.open(share_id).await? else {
        return Ok(());
    };
    let handles = doc.status().await?.handles;
    for _ in 1..handles {
        doc.close().await?;
    }
    Ok(())
}

/// Deletes the mirrored files under `root`, prunes the directories that
/// emptied, and removes `root` itself when nothing else lives in it. Files
/// the user keeps next to the mirror (see the local-mirror conflict rule) are
/// left alone, so `root` survives in that case.
///
/// Every delete goes through [`SafeRoot`]'s handle-bound containment
/// (DOC-KEY-006), so a symlink planted inside the root can never redirect a
/// delete outside it: a mirrored path that resolves through a symlink is
/// refused, logged and skipped rather than followed.
async fn remove_materialized_files(
    root: PathBuf,
    relative_paths: Vec<String>,
) -> std::io::Result<()> {
    tokio::task::spawn_blocking(move || {
        if !root.is_absolute() {
            return Err(std::io::Error::other("materialized root is not absolute"));
        }
        if !root.exists() {
            return Ok(());
        }
        let root = SafeRoot::new(&root)?;
        let mut dirs = Vec::new();
        for rel in relative_paths {
            let Ok(rel) = LocalRelPath::parse(
                rel.split('/')
                    .filter(|segment| !segment.is_empty())
                    .map(|segment| segment.as_bytes().to_vec())
                    .collect(),
            ) else {
                continue;
            };
            match root.remove_file(&rel) {
                Ok(()) => {}
                Err(ContainmentError::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(err)
                    if err.is_symlink_refusal()
                        || matches!(err, ContainmentError::EscapesRoot(_)) =>
                {
                    tracing::warn!(
                        root = %root.canonical().display(),
                        path = %rel.as_pathbuf().display(),
                        error = %err,
                        "purge skipped a mirrored path that resolves through a symlink"
                    );
                }
                Err(err) => return Err(containment_io(err)),
            }
            let mut parent = rel.parent();
            while let Some(dir) = parent {
                parent = dir.parent();
                dirs.push(dir);
            }
        }
        // Deepest first: an emptied child must go before its parent.
        dirs.sort_by_key(|dir| std::cmp::Reverse(dir.as_bytes()));
        dirs.dedup();
        for dir in dirs {
            let _ = root.remove_dir(&dir);
        }
        match std::fs::remove_dir(root.canonical()) {
            Ok(()) => Ok(()),
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::NotFound | std::io::ErrorKind::DirectoryNotEmpty
                ) =>
            {
                Ok(())
            }
            Err(e) => Err(e),
        }
    })
    .await
    .map_err(std::io::Error::other)?
}

fn containment_io(err: ContainmentError) -> std::io::Error {
    match err {
        ContainmentError::Io(err) => err,
        err => std::io::Error::other(err),
    }
}

/// Collects the regular files under `dir` as snapshot inputs, named by their
/// path relative to `root` with forward slashes. Symlinks are skipped.
fn collect_snapshot_files(
    root: &Path,
    dir: &Path,
    files: &mut Vec<crate::services::space_v2::SnapshotFile>,
) -> std::io::Result<()> {
    let mut entries: Vec<_> = std::fs::read_dir(dir)?.collect::<std::io::Result<Vec<_>>>()?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let path = entry.path();
        let metadata = entry.metadata()?;
        if metadata.file_type().is_symlink() {
            continue;
        }
        if metadata.is_dir() {
            collect_snapshot_files(root, &path, files)?;
            continue;
        }
        if !metadata.is_file() {
            continue;
        }
        let relative = path
            .strip_prefix(root)
            .map_err(|_| std::io::Error::other("path outside the space root"))?
            .to_string_lossy()
            .replace('\\', "/");
        let mtime_secs = metadata
            .modified()
            .ok()
            .and_then(|modified| modified.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|duration| duration.as_secs());
        files.push(crate::services::space_v2::SnapshotFile {
            path: relative,
            source: path,
            mtime_secs,
        });
    }
    Ok(())
}
