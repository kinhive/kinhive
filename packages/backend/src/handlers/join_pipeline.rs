//! Decomposed pipeline steps for the share-join flow.
//!
//! Each step is independently testable and covers one phase of the join
//! lifecycle. The handler (`share_join`) calls them sequentially.

use std::{path::PathBuf, sync::Arc};

use iroh_docs::DocTicket;

use crate::activity::ActivityEventKind;
use crate::api_types::Share;
use crate::entitlement_store::StoredEntitlement;
use crate::error::AppError;
use crate::fs::RootPathPurpose;
use crate::ticket_policy::{JoinContext, TicketConstraint, TicketStatus};
use crate::ticket_store::{StoredIssuedTicket, StoredJoinedTicket};
use crate::{AppState, SHARE_JOIN_IMPORT_TIMEOUT};

// ── Intermediate types ───────────────────────────────────────────────────────

/// Result of local ticket validation (step 1).
pub struct ValidatedLocalTicket {
    pub record: StoredIssuedTicket,
    pub already_bound: bool,
    pub consumer_peer_id: String,
}

/// Result of entitlement validation (step 2).
pub struct ValidatedEntitlement {
    pub entitlement: StoredEntitlement,
    pub requester_node_id: String,
}

/// Result of importing and syncing the document (step 4).
pub struct ImportedDoc {
    pub doc: iroh_docs::api::Doc,
    pub capability: &'static str,
    pub ticket_peer_ids: Vec<String>,
}

// ── Step 1: Local ticket lookup + Cedar policy ───────────────────────────────

pub async fn validate_local_ticket(
    state: &AppState,
    ticket_str: &str,
) -> Result<Option<ValidatedLocalTicket>, AppError> {
    let local_record = state
        .ticket_store
        .get_issued_by_ticket_string(ticket_str)
        .await
        .ok()
        .flatten();

    let Some(record) = local_record else {
        return Ok(None);
    };

    let consumer_peer_id = state.endpoint.id().to_string();
    let already_bound = state
        .ticket_store
        .is_consumer_bound(&record.id, &consumer_peer_id)
        .await
        .unwrap_or(false);

    if matches!(record.status, TicketStatus::Revoked | TicketStatus::Expired)
        || (record.status == TicketStatus::Claimed && !already_bound)
    {
        return Err(AppError::bad_request("ticket unavailable"));
    }

    if let Some(ref cedar_text) = record.cedar_policy {
        let now_ts = chrono::Utc::now().timestamp();
        let consumer_count = state
            .ticket_store
            .get_consumer_count(&record.id)
            .await
            .unwrap_or(record.use_count);
        let ctx = JoinContext {
            current_timestamp: now_ts,
            use_count: if already_bound { 0 } else { consumer_count },
        };
        let decision =
            state
                .policy_engine
                .evaluate_join(&record.id, &record.share_id, cedar_text, &ctx);
        if !decision.allowed {
            return Err(AppError::forbidden(format!(
                "policy denied: {}",
                decision.reason
            )));
        }
    }

    Ok(Some(ValidatedLocalTicket {
        record,
        already_bound,
        consumer_peer_id,
    }))
}

// ── Step 2: Entitlement validation ───────────────────────────────────────────

pub async fn validate_entitlement(
    state: &AppState,
    entitlement_id: &str,
    local_ticket: &ValidatedLocalTicket,
) -> Result<ValidatedEntitlement, AppError> {
    let requester_node_id = state.endpoint.id().to_string();

    let ent = state
        .ticket_store
        .get_entitlement_by_id(entitlement_id)
        .await
        .map_err(|e| {
            eprintln!("[shareJoin] entitlement lookup error: {e}");
            AppError::internal("entitlement lookup failed")
        })?
        .ok_or_else(|| AppError::bad_request("entitlement not found"))?;

    if ent.issued_ticket_id != local_ticket.record.id {
        return Err(AppError::forbidden(
            "entitlement does not belong to this ticket",
        ));
    }

    if matches!(ent.status, TicketStatus::Revoked | TicketStatus::Expired) {
        return Err(AppError::bad_request("entitlement unavailable"));
    }
    if ent.status == TicketStatus::Claimed
        && ent.grantee_node_id.as_deref() != Some(&requester_node_id)
    {
        return Err(AppError::forbidden("entitlement claimed by another node"));
    }

    if let Some(ref bound) = ent.grantee_node_id
        && *bound != requester_node_id
    {
        return Err(AppError::forbidden("entitlement bound to a different node"));
    }

    if let Some(ref cedar_text) = ent.cedar_policy {
        let now_ts = chrono::Utc::now().timestamp();
        let ctx = JoinContext {
            current_timestamp: now_ts,
            use_count: ent.use_count,
        };
        let decision = state.policy_engine.evaluate_entitlement_join(
            &ent.entitlement_id,
            &local_ticket.record.share_id,
            cedar_text,
            &ctx,
        );
        if !decision.allowed {
            return Err(AppError::forbidden(format!(
                "entitlement policy denied: {}",
                decision.reason
            )));
        }
    }

    Ok(ValidatedEntitlement {
        entitlement: ent,
        requester_node_id,
    })
}

// ── Step 3: Foreign entitlement claim ────────────────────────────────────────

pub async fn claim_remote_entitlement(
    state: &AppState,
    ticket: &DocTicket,
    ticket_str: &str,
    entitlement_id: &str,
) -> Result<(), AppError> {
    let mut last_err: Option<String> = None;
    for node in &ticket.nodes {
        match crate::entitlement_claim::claim_entitlement_remote(
            &state.endpoint,
            node.clone(),
            ticket_str,
            entitlement_id,
        )
        .await
        {
            Ok(resp) => {
                if resp.ok {
                    return Ok(());
                } else {
                    return Err(AppError::forbidden(format!(
                        "entitlement claim denied by {}: {}",
                        node.id,
                        resp.error.unwrap_or_else(|| "denied".into())
                    )));
                }
            }
            Err(e) => {
                last_err = Some(format!("{e:#}"));
                continue;
            }
        }
    }
    Err(AppError::forbidden(format!(
        "could not claim entitlement against any ticket node: {}",
        last_err.unwrap_or_else(|| "unknown".into())
    )))
}

// ── Step 4: Import ticket + start sync ───────────────────────────────────────

pub async fn import_and_start_sync(
    state: &AppState,
    ticket: DocTicket,
) -> Result<ImportedDoc, AppError> {
    let ticket_nodes = ticket.nodes.clone();
    let ticket_peer_ids: Vec<String> = ticket.nodes.iter().map(|n| n.id.to_string()).collect();

    let capability = match ticket.capability {
        iroh_docs::Capability::Write(_) => "Write",
        iroh_docs::Capability::Read(_) => "Read",
    };

    // Trust all nodes from the ticket
    for node_addr in &ticket_nodes {
        state.auth.allow(node_addr.id);
    }
    if let Err(err) = state
        .trusted_peers
        .remember_many(ticket_nodes.iter().map(|n| n.id))
        .await
    {
        eprintln!("[shareJoin] Failed to persist trusted peers: {}", err);
    }

    // ── Dual-write: emit whitelist + trust events ────────────────────────
    {
        use crate::domain::event_emitter::{emit, peer_event};
        use crate::domain::peer_reducer::PeerEvent;

        let events: Vec<_> = ticket_nodes
            .iter()
            .flat_map(|n| {
                let nid = n.id.to_string();
                let e1 = peer_event(
                    nid.clone(),
                    PeerEvent::Whitelisted {
                        node_id: nid.clone(),
                    },
                );
                let e2 = peer_event(nid.clone(), PeerEvent::TrustAdded { node_id: nid });
                [e1, e2]
            })
            .collect();
        emit(&state.ticket_store, &events).await;
    }

    let doc = tokio::time::timeout(SHARE_JOIN_IMPORT_TIMEOUT, state.docs.import(ticket))
        .await
        .map_err(|_| AppError::timeout("share join timed out"))?
        .map_err(|e| {
            eprintln!("[shareJoin] Failed to import ticket: {}", e);
            AppError::bad_request("failed to import ticket")
        })?;

    if let Err(err) = doc.start_sync(ticket_nodes).await {
        eprintln!("[shareJoin] Failed to start doc sync: {}", err);
    }

    Ok(ImportedDoc {
        doc,
        capability,
        ticket_peer_ids,
    })
}

// ── Step 5: Record peer grants ───────────────────────────────────────────────

pub async fn record_peer_grants(
    state: &AppState,
    imported: &ImportedDoc,
    entitlement: Option<&ValidatedEntitlement>,
) {
    let grant_cap = if imported.capability == "Write" {
        crate::peer_grant_store::GrantCapability::Write
    } else {
        crate::peer_grant_store::GrantCapability::Read
    };
    let ent_id_ref = entitlement.map(|e| e.entitlement.entitlement_id.as_str());
    let share_id_str = imported.doc.id().to_string();
    for peer_id in &imported.ticket_peer_ids {
        if let Err(e) = state
            .ticket_store
            .upsert_peer_grant(peer_id, &share_id_str, grant_cap, ent_id_ref)
            .await
        {
            eprintln!("[shareJoin] Failed to record peer grant: {e}");
        }
    }

    // ── Dual-write: emit grant events ────────────────────────────────────
    {
        use crate::domain::event_emitter::{emit, peer_event};
        use crate::domain::peer_reducer::PeerEvent;

        let cap_str = imported.capability.to_string();
        let events: Vec<_> = imported
            .ticket_peer_ids
            .iter()
            .map(|peer_id| {
                peer_event(
                    peer_id,
                    PeerEvent::GrantCreated {
                        node_id: peer_id.clone(),
                        share_id: share_id_str.clone(),
                        capability: cap_str.clone(),
                        entitlement_id: ent_id_ref.map(String::from),
                    },
                )
            })
            .collect();
        emit(&state.ticket_store, &events).await;
    }
}

// ── Step 6: Setup root path + watcher/read-sync ──────────────────────────────

pub async fn setup_root_path(
    state: Arc<AppState>,
    doc_id: iroh_docs::NamespaceId,
    capability: &str,
    input_root_path: Option<String>,
) -> Result<Option<String>, AppError> {
    // Always honour the joiner's requested root path. The previous behaviour
    // read `meta:rootPath` from the Iroh doc for Write joins, but that key
    // stores the *owner's* local path which is meaningless on a different peer.
    let root_path = input_root_path;

    if let Some(ref path) = root_path {
        // Both Read and Write joiners receive content into this directory, so
        // validate it as a download target regardless of capability.
        crate::fs::validate_root_path(
            PathBuf::from(path).as_path(),
            RootPathPurpose::DownloadTarget,
        )
        .map_err(|err| AppError::bad_request(format!("invalid rootPath: {err}")))?;
    }

    if let Some(ref path) = root_path {
        if capability == "Write" {
            // Generate a per-space author for the joiner so their writes are
            // attributable to a space-scoped identity (no cross-space correlation).
            let author_id = state.docs.author_create().await.map_err(|e| {
                AppError::internal(format!("failed to create per-space author: {e}"))
            })?;
            state
                .mirror_state
                .upsert_space_author(&doc_id.to_string(), &author_id.to_string())
                .await
                .map_err(|e| AppError::internal(format!("failed to persist space author: {e}")))?;

            super::shares::start_bidirectional_sync(
                state.clone(),
                doc_id,
                PathBuf::from(path),
                "shareJoin",
            )
            .await;
        } else {
            if let Err(err) = state
                .mirror_state
                .upsert_read_mirror_root(&doc_id.to_string(), path)
                .await
            {
                eprintln!("[shareJoin] Failed to persist read mirror root: {}", err);
            }
            super::shares::start_read_sync_background(state.clone(), doc_id, PathBuf::from(path))
                .await;
        }
    }

    Ok(root_path)
}

// ── Step 7: Consume local ticket (bind + increment) ─────────────────────────

pub async fn consume_local_ticket(
    state: &AppState,
    local_ticket: &ValidatedLocalTicket,
) -> Option<String> {
    if local_ticket.already_bound {
        return Some(local_ticket.record.id.clone());
    }

    let newly_bound = state
        .ticket_store
        .bind_consumer(&local_ticket.record.id, &local_ticket.consumer_peer_id)
        .await
        .unwrap_or(false);

    if newly_bound {
        let new_count = state
            .ticket_store
            .increment_use_count(&local_ticket.record.id)
            .await
            .unwrap_or(local_ticket.record.use_count + 1);

        let max_uses = local_ticket
            .record
            .constraints
            .iter()
            .find_map(|c| match c {
                TicketConstraint::MaxUses { max } => Some(*max),
                #[allow(unreachable_patterns)]
                _ => None,
            });

        if let Some(max) = max_uses
            && new_count >= max
        {
            state
                .ticket_store
                .update_status(&local_ticket.record.id, &TicketStatus::Claimed)
                .await
                .ok();
        }

        // ── Dual-write: emit consumer bound event ────────────────────────
        {
            use crate::domain::event_emitter::{emit_one, ticket_event};
            use crate::domain::ticket_reducer::TicketEvent;

            emit_one(
                &state.ticket_store,
                ticket_event(
                    &local_ticket.record.id,
                    TicketEvent::ConsumerBound {
                        consumer_peer_id: local_ticket.consumer_peer_id.clone(),
                    },
                ),
            )
            .await;
        }
    }

    Some(local_ticket.record.id.clone())
}

// ── Step 8: Finalize — claim entitlement, record joined ticket, activity ─────

pub async fn finalize_join(
    state: &AppState,
    doc_id: iroh_docs::NamespaceId,
    raw_ticket: String,
    root_path: Option<String>,
    capability: &str,
    consumed_ticket_id: Option<String>,
    entitlement: Option<&ValidatedEntitlement>,
) -> Share {
    // Claim entitlement
    if let Some(ent) = entitlement
        && let Err(e) = state
            .ticket_store
            .claim_entitlement(&ent.entitlement.entitlement_id, &ent.requester_node_id)
            .await
    {
        eprintln!(
            "[shareJoin] Failed to claim entitlement {}: {}",
            ent.entitlement.entitlement_id, e
        );
    }

    // ── Dual-write: emit entitlement claimed event ───────────────────────
    if let Some(ent) = entitlement {
        use crate::domain::event_emitter::{emit_one, ticket_event};
        use crate::domain::ticket_reducer::TicketEvent;

        emit_one(
            &state.ticket_store,
            ticket_event(
                consumed_ticket_id
                    .as_deref()
                    .unwrap_or(&ent.entitlement.issued_ticket_id),
                TicketEvent::EntitlementClaimed {
                    entitlement_id: ent.entitlement.entitlement_id.clone(),
                    claimer_node_id: ent.requester_node_id.clone(),
                },
            ),
        )
        .await;
    }

    let joined_id = crate::ticket_store::next_ticket_id(state);
    let joined_record = StoredJoinedTicket {
        id: joined_id.clone(),
        share_id: doc_id.to_string(),
        ticket: raw_ticket,
        joined_at: chrono::Utc::now().to_rfc3339(),
        root_path: root_path.clone(),
        issued_ticket_id: consumed_ticket_id,
    };
    state.ticket_store.insert_joined(&joined_record).await.ok();

    state
        .record_activity(
            ActivityEventKind::ShareJoined,
            format!("Joined share {}", doc_id),
            Some(doc_id.to_string()),
            None,
            Some(joined_id),
        )
        .await;

    Share {
        id: doc_id.to_string(),
        name: None,
        created_at: None,
        root_path,
        capability: capability.to_string(),
    }
}
