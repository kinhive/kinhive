//! Space creation and removal, including storage release and materialized-file cleanup.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::str::FromStr;
use std::sync::Arc;

use super::sync_registration::start_bidirectional_sync;
use iroh_docs::api::DocsApi;

use crate::AppState;
use crate::activity::ActivityEventKind;
use crate::domain::sync_reducer::SyncEvent;
use crate::error::AppError;
use crate::store::event_emitter::emit_strict;
use crate::store::event_emitter::peer_event;
use crate::store::event_emitter::sync_event;
use crate::store::event_emitter::ticket_event;
use crate::ticket_policy::TicketStatus;

/// Result of creating a new share (space).
pub struct CreatedShare {
    pub id: crate::domain::space::SpaceId,
    pub name: String,
    pub created_at: String,
    pub root_path: Option<String>,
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

    let doc = state
        .docs
        .create()
        .await
        .map_err(|e| AppError::internal(format!("failed to create doc: {e}")))?;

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

    Ok(CreatedShare {
        id: space_id,
        name,
        created_at,
        root_path,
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
    for grant in &share_grants {
        events.push(peer_event(
            &grant.node_id,
            crate::domain::peer_reducer::PeerEvent::GrantRevoked {
                node_id: grant.node_id.clone(),
                share_id: grant.share_id.clone(),
            },
        ));
    }
    for peer_id in &whitelist_revoked_peers {
        events.push(peer_event(
            peer_id,
            crate::domain::peer_reducer::PeerEvent::WhitelistRevoked {
                node_id: peer_id.clone(),
            },
        ));
    }
    emit_strict(&state.ticket_store, &events)
        .await
        .map_err(|e| AppError::internal(format!("failed to remove share state: {e}")))?;

    // Stop the watcher for this share
    state.watchers.stop_watcher(&share_id).await;
    let _ = state.read_sync.stop_doc(&share_id).await;
    for peer_id in whitelist_revoked_peers {
        if let Ok(id) = iroh::EndpointId::from_str(&peer_id) {
            state.auth.revoke(id);
        }
    }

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
async fn remove_materialized_files(
    root: PathBuf,
    relative_paths: Vec<String>,
) -> std::io::Result<()> {
    use std::path::Component;

    tokio::task::spawn_blocking(move || {
        if !root.is_absolute() {
            return Err(std::io::Error::other("materialized root is not absolute"));
        }
        let mut dirs = BTreeSet::new();
        for rel in relative_paths {
            let rel = std::path::Path::new(&rel);
            if rel.components().any(|c| !matches!(c, Component::Normal(_))) {
                continue;
            }
            match std::fs::remove_file(root.join(rel)) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(e),
            }
            let mut parent = rel.parent();
            while let Some(dir) = parent.filter(|p| !p.as_os_str().is_empty()) {
                dirs.insert(root.join(dir));
                parent = dir.parent();
            }
        }
        for dir in dirs.iter().rev() {
            let _ = std::fs::remove_dir(dir);
        }
        match std::fs::remove_dir(&root) {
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
