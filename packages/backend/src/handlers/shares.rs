//! Share handlers: CRUD, ticket issuance, join, sync progress.

use std::{path::PathBuf, str::FromStr, sync::Arc};

use axum::{Json, extract::State};
use futures_util::StreamExt;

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
use crate::services::share_service;
use crate::ticket_policy::{
    TicketConstraint, TicketPolicyEngine, TicketStatus, constraints_display_label,
    default_constraints,
};
use crate::ticket_store::StoredIssuedTicket;

use crate::api_types::ErrorResponse;

// ── Doc-reading helpers (delegated to share_service) ─────────────────────────

/// Low-level metadata helper (used at startup before AppState is built).
pub use share_service::read_meta;

/// Re-export for internal use by other handlers.
pub(crate) use share_service::read_doc_string_key;

// Re-export sync functions used by lib.rs and join_pipeline.
pub(crate) use share_service::start_bidirectional_sync;
pub use share_service::start_read_sync_background;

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
    share_service::remove_share(&state, &input.share_id).await?;
    Ok(Json(serde_json::json!({})))
}
