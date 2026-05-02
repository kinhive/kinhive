//! Share handlers: CRUD, ticket issuance, join, sync progress.

use std::{collections::HashMap, path::PathBuf, str::FromStr, sync::Arc, time::Duration};

use axum::{Json, extract::State};
use bytes::Bytes;
use futures_util::StreamExt;
use iroh_blobs::api::Store as BlobsStore;
use iroh_docs::{api::DocsApi, store::Query};

use crate::AppState;
use crate::activity::ActivityEventKind;
use crate::api_types::{
    EntitlementRecord, Share, ShareCreateInput, ShareJoinInput, ShareRemoveInput,
    ShareSyncProgressQuery, ShareSyncProgressResponse, ShareTicketInput, TicketResponse,
    ValidatePathInput, ValidatePathResponse,
};
use crate::entitlement_store::StoredEntitlement;
use crate::error::AppError;
use crate::fs::{RootPathPurpose, validate_root_path};
use crate::mirror_state::PathKind;
use crate::reconciler::{IncomingManifestEntry, ReconcilerConfig};
use crate::sync::{FsApplyResultKind, FsApplyWork, ReadSyncManager};
use crate::ticket_policy::{
    TicketConstraint, TicketPolicyEngine, TicketStatus, constraints_display_label,
    default_constraints,
};
use crate::ticket_store::StoredIssuedTicket;

use crate::api_types::ErrorResponse;

// ── Doc-reading helpers ──────────────────────────────────────────────────────

/// Low-level metadata helper (used at startup before AppState is built).
pub async fn read_meta(
    docs: &DocsApi,
    blobs: &BlobsStore,
    doc_id: &iroh_docs::NamespaceId,
    key: &str,
) -> Option<String> {
    let doc = docs.open(*doc_id).await.ok()??;
    let entry = doc
        .get_one(Query::single_latest_per_key().key_exact(key))
        .await
        .ok()??;
    let bytes = blobs.get_bytes(entry.content_hash()).await.ok()?;
    String::from_utf8(bytes.to_vec()).ok()
}

pub(crate) async fn read_doc_string_key(
    state: &AppState,
    doc_id: &iroh_docs::NamespaceId,
    key: &str,
) -> Option<String> {
    read_meta(&state.docs, &state.blobs, doc_id, key).await
}

/// Fetch a map from relative file path to its true byte size as recorded in
/// the `meta:file:` document entries.
///
/// This is needed to correctly reconstruct 0-byte files on the reader side.
/// The watcher stores a 1-byte null sentinel (`\x00`) in the `file:` doc key
/// instead of an empty blob (iroh-docs rejects truly empty blobs).  The
/// `"size"` field in the companion `meta:file:` entry carries the truthful
/// file size, so the reader can write an empty file when size is 0.
///
/// # Known limitation
///
/// A genuine 1-byte file whose sole content byte is `\x00` appears identical
/// to a 0-byte sentinel at the wire level.  The `"size"` field disambiguates
/// on the reader side, so the file is still written correctly.  A future wire
/// format revision (e.g. a content-type flag or a length-prefix) could
/// eliminate the ambiguity entirely.
pub(crate) async fn fetch_meta_sizes(
    doc: &iroh_docs::api::Doc,
    blobs: &BlobsStore,
) -> HashMap<String, u64> {
    let mut sizes: HashMap<String, u64> = HashMap::new();
    let meta_query = Query::single_latest_per_key().key_prefix("meta:file:");
    let Ok(stream) = doc.get_many(meta_query).await else {
        return sizes;
    };
    tokio::pin!(stream);
    while let Some(Ok(entry)) = stream.next().await {
        let key = String::from_utf8_lossy(entry.key()).to_string();
        if let Some(rel) = key.strip_prefix("meta:file:")
            && !rel.is_empty()
            && let Ok(raw) = blobs.get_bytes(entry.content_hash()).await
            && let Ok(val) = serde_json::from_slice::<serde_json::Value>(&raw)
            && let Some(sz) = val["size"].as_u64()
        {
            sizes.insert(rel.to_owned(), sz);
        }
    }
    sizes
}

// ── Handler implementations ──────────────────────────────────────────────────

#[utoipa::path(
    get,
    path = "/api/sharesList",
    responses((status = 200, description = "List all shares", body = [Share]))
)]
pub async fn shares_list(State(state): State<Arc<AppState>>) -> Json<Vec<Share>> {
    let mut shares = Vec::new();

    if let Ok(mut stream) = state.docs.list().await {
        while let Some(Ok((doc_id, capability))) = stream.next().await {
            let name = read_doc_string_key(&state, &doc_id, "meta:name").await;
            let created_at = read_doc_string_key(&state, &doc_id, "meta:createdAt").await;
            let share_id_str = doc_id.to_string();

            // Prefer the locally-persisted mirror root (correct for both owner
            // and joiner) over the doc's meta:rootPath (which is always the
            // owner's local path and meaningless on other peers).
            let root_path = match state.mirror_state.get_read_mirror_root(&share_id_str).await {
                Ok(Some(local_root)) => Some(local_root),
                _ => read_doc_string_key(&state, &doc_id, "meta:rootPath").await,
            };

            let capability_str = match capability {
                iroh_docs::CapabilityKind::Write => "Write".to_string(),
                iroh_docs::CapabilityKind::Read => "Read".to_string(),
            };

            shares.push(Share {
                id: share_id_str,
                name,
                created_at,
                root_path,
                capability: capability_str,
            });
        }
    }

    Json(shares)
}

#[utoipa::path(
    get,
    path = "/api/shareSyncProgress",
    params(("shareId" = String, Query, description = "Share id to fetch sync progress for")),
    responses(
        (status = 200, description = "Sync progress for share", body = ShareSyncProgressResponse),
        (status = 404, description = "No sync progress found", body = ErrorResponse)
    )
)]
pub async fn share_sync_progress(
    State(state): State<Arc<AppState>>,
    axum::extract::Query(query): axum::extract::Query<ShareSyncProgressQuery>,
) -> Result<Json<ShareSyncProgressResponse>, AppError> {
    let progress = state
        .read_sync
        .get_progress(&query.share_id)
        .await
        .ok_or_else(|| AppError::not_found("progress not found"))?;

    Ok(Json(ShareSyncProgressResponse {
        share_id: progress.share_id,
        phase: progress.phase,
        processed_items: progress.processed_items,
        total_items: progress.total_items,
        updated_at: chrono::DateTime::<chrono::Utc>::from(progress.updated_at).to_rfc3339(),
        message: progress.message,
        is_error: progress.is_error,
    }))
}

#[utoipa::path(
    post,
    path = "/api/shareCreate",
    request_body = ShareCreateInput,
    responses(
        (status = 200, description = "Created share", body = Share),
        (status = 400, description = "Bad request", body = ErrorResponse)
    )
)]
pub async fn share_create(
    State(state): State<Arc<AppState>>,
    Json(input): Json<ShareCreateInput>,
) -> Result<Json<Share>, AppError> {
    if let Some(ref path) = input.root_path {
        validate_root_path(PathBuf::from(path).as_path(), RootPathPurpose::ShareSource)
            .map_err(|err| AppError::bad_request(format!("invalid rootPath: {err}")))?;
    }

    let doc = state.docs.create().await.unwrap();
    let author_id = state.docs.author_default().await.unwrap();
    let created_at = chrono::Utc::now().to_rfc3339();

    doc.set_bytes(author_id, "meta:name", input.name.as_bytes().to_vec())
        .await
        .unwrap();
    doc.set_bytes(author_id, "meta:createdAt", created_at.as_bytes().to_vec())
        .await
        .unwrap();

    if let Some(ref path) = input.root_path {
        // NOTE: We intentionally do NOT write meta:rootPath to the iroh doc.
        // That key would expose the owner's local filesystem path to every
        // peer who joins (iroh-docs replicates all keys). The local path is
        // persisted in the SQLite read_mirror_configs table instead, which
        // stays private to this node.
        start_bidirectional_sync(state.clone(), doc.id(), PathBuf::from(path), "shareCreate").await;
    }

    let created = Share {
        id: doc.id().to_string(),
        name: Some(input.name),
        created_at: Some(created_at),
        root_path: input.root_path,
        capability: "Write".to_string(),
    };

    state
        .record_activity(
            ActivityEventKind::ShareCreated,
            format!("Created share {}", created.id),
            Some(created.id.clone()),
            None,
            None,
        )
        .await;

    Ok(Json(created))
}

#[utoipa::path(
    post,
    path = "/api/shareTicket",
    request_body = ShareTicketInput,
    responses(
        (status = 200, description = "Generated share ticket", body = TicketResponse),
        (status = 400, description = "Bad request", body = ErrorResponse),
        (status = 500, description = "Failed to generate ticket", body = ErrorResponse)
    )
)]
pub async fn share_ticket(
    State(state): State<Arc<AppState>>,
    Json(input): Json<ShareTicketInput>,
) -> Result<Json<TicketResponse>, AppError> {
    let doc_id = iroh_docs::NamespaceId::from_str(&input.doc_id)
        .map_err(|_| AppError::bad_request("invalid share id"))?;

    let doc = state.docs.open(doc_id).await.map_err(|e| {
        eprintln!("[shareTicket] Failed to open doc: {}", e);
        AppError::bad_request("share not found")
    })?;
    let doc = doc.ok_or_else(|| AppError::bad_request("share not found"))?;

    let mode = match input.mode.as_str() {
        "Write" => iroh_docs::api::protocol::ShareMode::Write,
        _ => iroh_docs::api::protocol::ShareMode::Read,
    };

    let ticket = doc
        .share(
            mode,
            iroh_docs::api::protocol::AddrInfoOptions::RelayAndAddresses,
        )
        .await
        .map_err(|e| {
            eprintln!("[shareTicket] Failed to generate ticket: {}", e);
            AppError::internal("failed to generate ticket")
        })?;

    let ticket_id = crate::ticket_store::next_ticket_id(&state);
    let created_at = chrono::Utc::now().to_rfc3339();
    let ticket_str = ticket.to_string();
    let constraints = input.constraints.unwrap_or_else(default_constraints);

    // Generate Cedar policy from constraints
    let created_ts = chrono::DateTime::parse_from_rfc3339(&created_at)
        .map(|dt| dt.timestamp())
        .unwrap_or(0);
    let cedar_policy = TicketPolicyEngine::generate_permit_policy(
        &ticket_id,
        &input.doc_id,
        &constraints,
        created_ts,
    );
    let constraints_label = constraints_display_label(&constraints);

    let stored = StoredIssuedTicket {
        id: ticket_id.clone(),
        share_id: input.doc_id.clone(),
        mode: input.mode.clone(),
        ticket: ticket_str.clone(),
        status: TicketStatus::Pending,
        created_at: created_at.clone(),
        expires_at: input.expires_at.clone(),
        use_count: 0,
        constraints: constraints.clone(),
        cedar_policy: Some(cedar_policy),
    };

    // iroh generates deterministic ticket strings for the same doc+mode+node,
    // so repeated calls must reuse the same issued ticket row atomically.
    let effective_ticket = state
        .ticket_store
        .find_or_create_issued(&stored)
        .await
        .map_err(|e| {
            eprintln!("[shareTicket] Failed to persist ticket: {}", e);
            AppError::internal("failed to store ticket")
        })?;

    // Guard: the underlying ticket must be pending.  Iroh tickets are
    // deterministic per doc+mode+node, so a claimed or revoked ticket
    // collides on the same string.  Creating entitlements against an
    // inactive ticket would produce unusable links — surface a clear
    // error instead so the caller can revoke or re-share.
    if !matches!(effective_ticket.status, TicketStatus::Pending) {
        let label = match effective_ticket.status {
            TicketStatus::Claimed => "already fully claimed",
            TicketStatus::Revoked => "revoked",
            TicketStatus::Expired => "expired",
            TicketStatus::Pending => unreachable!(),
        };
        return Err(AppError::conflict(format!(
            "cannot issue new link: the underlying ticket is {label} — \
             revoke or re-share the folder to generate a fresh ticket",
        )));
    }

    // Create entitlement records for this ticket.
    let count = input.entitlement_count.max(1);
    let mut entitlement_records: Vec<EntitlementRecord> = Vec::with_capacity(count as usize);
    for _ in 0..count {
        let ent_id = uuid::Uuid::new_v4().to_string();
        let ent_cedar = TicketPolicyEngine::generate_entitlement_permit_policy(
            &ent_id,
            &input.doc_id,
            &constraints,
            created_ts,
        );
        let ent = StoredEntitlement {
            entitlement_id: ent_id,
            issued_ticket_id: effective_ticket.id.clone(),
            grantee_node_id: None,
            status: TicketStatus::Pending,
            max_uses: constraints
                .iter()
                .find_map(|c| match c {
                    TicketConstraint::MaxUses { max } => Some(*max),
                    #[allow(unreachable_patterns)]
                    _ => None,
                })
                .unwrap_or(1),
            use_count: 0,
            expires_at: input.expires_at.clone(),
            created_at: effective_ticket.created_at.clone(),
            cedar_policy: Some(ent_cedar),
        };
        state
            .ticket_store
            .insert_entitlement(&ent)
            .await
            .map_err(|e| {
                eprintln!("[shareTicket] Failed to create entitlement: {}", e);
                AppError::internal("failed to create entitlement")
            })?;
        entitlement_records.push(EntitlementRecord::from(ent));
    }

    let response = TicketResponse {
        id: effective_ticket.id.clone(),
        ticket: ticket_str,
        status: TicketStatus::Pending,
        created_at: effective_ticket.created_at,
        expires_at: input.expires_at,
        use_count: 0,
        constraints,
        constraints_label,
        entitlements: entitlement_records,
    };

    state
        .record_activity(
            ActivityEventKind::TicketIssued,
            format!("Issued {} ticket for share {}", input.mode, input.doc_id),
            Some(input.doc_id),
            None,
            Some(response.id.clone()),
        )
        .await;

    Ok(Json(response))
}

#[utoipa::path(
    post,
    path = "/api/shareJoin",
    request_body = ShareJoinInput,
    responses(
        (status = 200, description = "Joined share", body = Share),
        (status = 400, description = "Bad request", body = ErrorResponse),
        (status = 408, description = "Join timed out", body = ErrorResponse)
    )
)]
pub async fn share_join(
    State(state): State<Arc<AppState>>,
    Json(input): Json<ShareJoinInput>,
) -> Result<Json<Share>, AppError> {
    use super::join_pipeline::*;

    let raw_ticket = input.ticket.clone();

    // Step 1: Validate local ticket (if issued by this node)
    let local_ticket = validate_local_ticket(&state, &raw_ticket).await?;

    // Step 2: Validate entitlement (for local tickets)
    let entitlement = if let Some(ref lt) = local_ticket {
        Some(validate_entitlement(&state, &input.entitlement_id, lt).await?)
    } else {
        None
    };

    // Parse the iroh ticket
    let ticket = iroh_docs::DocTicket::from_str(&input.ticket)
        .map_err(|_| AppError::bad_request("invalid ticket"))?;
    if ticket.nodes.is_empty() {
        return Err(AppError::bad_request("ticket contains no nodes"));
    }

    // Step 3: Claim entitlement remotely (for foreign tickets)
    if local_ticket.is_none() {
        claim_remote_entitlement(&state, &ticket, &input.ticket, &input.entitlement_id).await?;
    }

    // Step 4: Import ticket + start sync
    let imported = import_and_start_sync(&state, ticket).await?;

    // Step 5: Record peer grants
    record_peer_grants(&state, &imported, entitlement.as_ref()).await;

    // Step 6: Setup root path + watcher/read-sync
    let root_path = setup_root_path(
        state.clone(),
        imported.doc.id(),
        imported.capability,
        input.root_path,
    )
    .await?;

    // Step 7: Consume local ticket
    let consumed_ticket_id = if let Some(ref lt) = local_ticket {
        consume_local_ticket(&state, lt).await
    } else {
        None
    };

    // Step 8: Finalize — claim entitlement, record joined ticket, activity
    let share = finalize_join(
        &state,
        imported.doc.id(),
        raw_ticket,
        root_path,
        imported.capability,
        consumed_ticket_id,
        entitlement.as_ref(),
    )
    .await;

    Ok(Json(share))
}

#[utoipa::path(
    post,
    path = "/api/validatePath",
    request_body = ValidatePathInput,
    responses(
        (status = 200, description = "Path validation result", body = ValidatePathResponse),
        (status = 400, description = "Bad request", body = ErrorResponse)
    )
)]
pub async fn validate_path(
    Json(input): Json<ValidatePathInput>,
) -> Result<Json<ValidatePathResponse>, AppError> {
    let purpose = match input.purpose.as_str() {
        "source" => RootPathPurpose::ShareSource,
        "target" => RootPathPurpose::DownloadTarget,
        _ => {
            return Ok(Json(ValidatePathResponse {
                valid: false,
                reason: Some("Invalid purpose".to_string()),
            }));
        }
    };

    match validate_root_path(PathBuf::from(&input.root_path).as_path(), purpose) {
        Ok(_) => Ok(Json(ValidatePathResponse {
            valid: true,
            reason: None,
        })),
        Err(err) => Ok(Json(ValidatePathResponse {
            valid: false,
            reason: Some(err.to_string()),
        })),
    }
}

#[utoipa::path(
    post,
    path = "/api/shareRemove",
    request_body = ShareRemoveInput,
    responses(
        (status = 200, description = "Share removed successfully", body = serde_json::Value),
        (status = 404, description = "Share not found", body = ErrorResponse)
    )
)]
pub async fn share_remove(
    State(state): State<Arc<AppState>>,
    Json(input): Json<ShareRemoveInput>,
) -> Result<Json<serde_json::Value>, AppError> {
    // Parse the share ID as a namespace ID
    let share_id = iroh_docs::NamespaceId::from_str(&input.share_id)
        .map_err(|_| AppError::bad_request("invalid share id"))?;

    // Verify the share exists by trying to open it
    let _doc = state
        .docs
        .open(share_id)
        .await
        .map_err(|e| {
            eprintln!("[shareRemove] Failed to open doc: {}", e);
            AppError::not_found("share not found")
        })?
        .ok_or_else(|| AppError::not_found("share not found"))?;

    // Revoke all issued tickets for this share and cascade to entitlements
    if let Ok(tickets) = state.ticket_store.list_issued().await {
        for t in &tickets {
            if t.share_id == input.share_id && t.status == TicketStatus::Pending {
                state
                    .ticket_store
                    .revoke_all_entitlements_for_ticket(&t.id)
                    .await
                    .ok();
            }
        }
    }
    state
        .ticket_store
        .revoke_all_for_share(&input.share_id)
        .await
        .ok();

    // Stop the watcher for this share
    state.watchers.stop_watcher(&share_id).await;

    // Record activity event
    state
        .record_activity(
            ActivityEventKind::ShareRemoved,
            format!("Removed share {}", input.share_id),
            Some(input.share_id),
            None,
            None,
        )
        .await;

    Ok(Json(serde_json::json!({})))
}

// ── Sync internals ───────────────────────────────────────────────────────────

pub(crate) async fn sync_read_mirror_once(
    state: &AppState,
    doc_id: iroh_docs::NamespaceId,
    root_path: PathBuf,
) -> anyhow::Result<()> {
    let share_id = doc_id.to_string();
    tokio::fs::create_dir_all(&root_path).await?;

    // Discover existing untracked local files and mark them as local extras so
    // incoming shared paths can detect collisions correctly.
    state
        .read_sync
        .set_progress(
            &share_id,
            "discovering-local-state",
            0,
            None,
            "Scanning local directory for pre-existing files".to_string(),
        )
        .await;
    for entry in walkdir::WalkDir::new(&root_path)
        .follow_links(false)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        if !entry.file_type().is_file() {
            continue;
        }
        let rel_path = match entry.path().strip_prefix(&root_path) {
            Ok(p) => p.to_string_lossy().replace('\\', "/"),
            Err(_) => continue,
        };
        if rel_path.is_empty() {
            continue;
        }
        if state
            .mirror_state
            .get_entry(&share_id, &rel_path)
            .await?
            .is_none()
        {
            state
                .mirror_state
                .upsert_entry(&share_id, &rel_path, PathKind::LocalExtra, None, None)
                .await?;
        }
    }

    let doc = state
        .docs
        .open(doc_id)
        .await?
        .ok_or_else(|| anyhow::anyhow!("doc not found: {}", doc_id))?;

    let mut incoming_manifest = Vec::new();
    state
        .read_sync
        .set_progress(
            &share_id,
            "fetching-manifest",
            0,
            None,
            "Reading shared manifest from document".to_string(),
        )
        .await;
    for attempt in 0..50u8 {
        incoming_manifest.clear();
        let query = Query::single_latest_per_key().key_prefix("file:");
        let stream = match tokio::time::timeout(Duration::from_secs(2), doc.get_many(query)).await {
            Ok(Ok(stream)) => stream,
            Ok(Err(err)) => return Err(err),
            Err(_) => {
                if attempt == 49 {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(200)).await;
                continue;
            }
        };
        tokio::pin!(stream);
        let deadline = tokio::time::Instant::now() + Duration::from_secs(2);

        loop {
            let now = tokio::time::Instant::now();
            if now >= deadline {
                break;
            }
            let next_item = tokio::time::timeout(deadline - now, stream.next()).await;
            let maybe = match next_item {
                Ok(value) => value,
                Err(_) => break,
            };
            let Some(entry) = maybe else {
                break;
            };
            let entry = entry?;
            let key = String::from_utf8_lossy(entry.key()).to_string();
            if !key.starts_with("file:") {
                continue;
            }
            let rel_path = key[5..].to_string();
            if rel_path.is_empty() {
                continue;
            }
            incoming_manifest.push(IncomingManifestEntry {
                relative_path: rel_path,
                content_hash: entry.content_hash().to_string(),
                last_seen_revision: entry.timestamp().to_string(),
            });
        }

        if !incoming_manifest.is_empty() || attempt == 49 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }

    incoming_manifest.sort_unstable_by(|a, b| a.relative_path.cmp(&b.relative_path));

    let tracked_cursor = state
        .mirror_state
        .mirrored_entries_cursor(&share_id, 2048)?;
    let local_extras: std::collections::HashSet<String> = state
        .mirror_state
        .list_local_extra_paths(&share_id)
        .await?
        .into_iter()
        .collect();

    let plan = crate::reconciler::plan_reconciliation_from_cursor_with_config(
        share_id.clone(),
        tracked_cursor,
        incoming_manifest.into_iter(),
        local_extras,
        ReconcilerConfig::default(),
    )?;

    // Build a map of true file sizes from meta:file: entries.
    let meta_sizes = fetch_meta_sizes(&doc, &state.blobs).await;

    state
        .read_sync
        .set_progress(
            &share_id,
            "applying-plan",
            0,
            Some(plan.actions.len() as u64),
            format!(
                "Applying {} planned filesystem operations",
                plan.actions.len()
            ),
        )
        .await;

    let mut apply_batch = Vec::with_capacity(plan.actions.len());
    for action in plan.actions {
        let action_rel: Option<&str> = match &action {
            crate::reconciler::ReconciliationAction::Create { relative_path, .. } => {
                Some(relative_path.as_str())
            }
            crate::reconciler::ReconciliationAction::Update { relative_path, .. } => {
                Some(relative_path.as_str())
            }
            crate::reconciler::ReconciliationAction::Rename { to_path, .. } => {
                Some(to_path.as_str())
            }
            crate::reconciler::ReconciliationAction::Delete { .. } => None,
        };

        let bytes = match &action {
            crate::reconciler::ReconciliationAction::Create { content_hash, .. }
            | crate::reconciler::ReconciliationAction::Update {
                new_content_hash: content_hash,
                ..
            }
            | crate::reconciler::ReconciliationAction::Rename { content_hash, .. } => {
                if action_rel.and_then(|r| meta_sizes.get(r)).copied() == Some(0) {
                    Some(Bytes::new())
                } else {
                    let hash = iroh_blobs::Hash::from_str(content_hash)?;
                    Some(state.blobs.get_bytes(hash).await?)
                }
            }
            crate::reconciler::ReconciliationAction::Delete { .. } => None,
        };
        apply_batch.push(FsApplyWork { action, bytes });
    }

    let apply_results = tokio::task::spawn_blocking({
        let root_path = root_path.clone();
        move || crate::sync::apply_batch(&root_path, apply_batch)
    })
    .await?;

    // Now process all results asynchronously (DB updates)
    let mut processed: u64 = 0;
    let mut throttle = ReadSyncManager::progress_throttle();

    for result in apply_results {
        match result.kind {
            FsApplyResultKind::Success {
                path_kind,
                content_hash,
                last_seen_revision,
            } => {
                if let Some(hash) = content_hash
                    && let Some(rev) = last_seen_revision
                {
                    state
                        .mirror_state
                        .upsert_entry(
                            &share_id,
                            &result.relative_path,
                            path_kind,
                            Some(&hash),
                            Some(&rev),
                        )
                        .await?;
                }
            }
            FsApplyResultKind::DeleteSuccess => {
                state
                    .mirror_state
                    .delete_entry(&share_id, &result.relative_path)
                    .await?;
            }
            FsApplyResultKind::Error { message } => {
                state
                    .mirror_state
                    .record_conflict(
                        &share_id,
                        &result.relative_path,
                        crate::mirror_state::ConflictKind::FileSystemApplyError,
                        &message,
                    )
                    .await?;
            }
        }

        processed += 1;
        if throttle.should_emit() {
            state
                .read_sync
                .set_progress(
                    &share_id,
                    "applying-plan",
                    processed,
                    None,
                    "Applying mirror updates".to_string(),
                )
                .await;
        }
    }

    for conflict in plan.new_conflicts {
        state
            .mirror_state
            .record_conflict(
                &share_id,
                &conflict.relative_path,
                conflict.kind,
                &conflict.details,
            )
            .await?;
    }

    state
        .read_sync
        .set_progress(
            &share_id,
            "completed",
            processed,
            None,
            "Mirror sync completed".to_string(),
        )
        .await;

    Ok(())
}

pub(crate) async fn start_read_sync_background(
    state: Arc<AppState>,
    doc_id: iroh_docs::NamespaceId,
    root_path: PathBuf,
) {
    let share_id = doc_id.to_string();
    state
        .read_sync
        .set_progress(
            &share_id,
            "queued",
            0,
            None,
            "Read mirror sync queued".to_string(),
        )
        .await;

    let task_state = state.clone();
    state
        .read_sync
        .start_or_replace(doc_id, async move {
            let mut ticker = ReadSyncManager::sync_interval();
            loop {
                ticker.tick().await;
                if let Err(err) =
                    sync_read_mirror_once(&task_state, doc_id, root_path.clone()).await
                {
                    task_state
                        .read_sync
                        .set_error(&share_id, format!("sync failed: {}", err))
                        .await;
                }
            }
        })
        .await;
}

/// Start bidirectional sync for a directory: watcher (local→doc) + read-sync
/// (doc→local). Used by both `share_create` and write-capable `share_join`.
pub(crate) async fn start_bidirectional_sync(
    state: Arc<AppState>,
    doc_id: iroh_docs::NamespaceId,
    root_path: PathBuf,
    label: &str,
) {
    // 1. Read-sync: pull remote doc changes → local FS
    if let Err(err) = state
        .mirror_state
        .upsert_read_mirror_root(&doc_id.to_string(), &root_path.to_string_lossy())
        .await
    {
        eprintln!("[{label}] Failed to persist read mirror root: {err}");
    }
    start_read_sync_background(state.clone(), doc_id, root_path.clone()).await;

    // 2. Watcher: push local FS changes → doc
    if let Err(e) = state.watchers.start_watcher(doc_id, root_path).await {
        eprintln!("[{label}] Failed to start watcher: {e}");
    }
}
