//! Ticket CRUD handlers: list, revoke, update constraints.

use std::str::FromStr;
use std::sync::Arc;

use axum::{Json, extract::State};

use crate::AppState;
use crate::activity::ActivityEventKind;
use crate::api_types::{
    ErrorResponse, IssuedTicketRecord, JoinedTicketRecord, TicketConstraintUpdateInput,
    TicketRevokeInput,
};
use crate::error::AppError;
use crate::ticket_policy::{TicketPolicyEngine, TicketStatus};

#[utoipa::path(
    get,
    path = "/api/tickets/issued",
    responses((status = 200, description = "List issued tickets", body = [IssuedTicketRecord]))
)]
pub async fn issued_tickets_list(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<IssuedTicketRecord>>, AppError> {
    let tickets = state.ticket_store.list_issued().await?;
    Ok(Json(
        tickets.into_iter().map(IssuedTicketRecord::from).collect(),
    ))
}

#[utoipa::path(
    get,
    path = "/api/tickets/joined",
    responses((status = 200, description = "List joined tickets", body = [JoinedTicketRecord]))
)]
pub async fn joined_tickets_list(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<JoinedTicketRecord>>, AppError> {
    let tickets = state.ticket_store.list_joined().await?;
    Ok(Json(
        tickets.into_iter().map(JoinedTicketRecord::from).collect(),
    ))
}

#[utoipa::path(
    post,
    path = "/api/tickets/revoke",
    request_body = TicketRevokeInput,
    responses(
        (status = 200, description = "Revoked or current ticket state", body = IssuedTicketRecord),
        (status = 404, description = "Ticket not found", body = ErrorResponse)
    )
)]
pub async fn ticket_revoke(
    State(state): State<Arc<AppState>>,
    Json(input): Json<TicketRevokeInput>,
) -> Result<Json<IssuedTicketRecord>, AppError> {
    let ticket = state
        .ticket_store
        .get_issued_by_id(&input.id)
        .await?
        .ok_or_else(|| AppError::not_found("ticket not found"))?;

    if ticket.status == TicketStatus::Pending {
        // Generate Cedar forbid policy and persist revocation
        let forbid_policy =
            TicketPolicyEngine::generate_forbid_policy(&ticket.id, &ticket.share_id);
        let new_cedar = if let Some(existing) = &ticket.cedar_policy {
            format!("{existing}\n{forbid_policy}")
        } else {
            forbid_policy
        };
        state
            .ticket_store
            .update_status(&input.id, &TicketStatus::Revoked)
            .await?;
        state
            .ticket_store
            .update_cedar_policy(&input.id, &new_cedar)
            .await
            .ok();

        state
            .record_activity(
                ActivityEventKind::TicketRevoked,
                format!("Revoked ticket {}", input.id),
                Some(ticket.share_id.clone()),
                None,
                Some(input.id.clone()),
            )
            .await;

        // Cascade: revoke all pending entitlements for this ticket.
        let entitlements = state
            .ticket_store
            .list_entitlements_for_ticket(&input.id)
            .await
            .unwrap_or_default();
        state
            .ticket_store
            .revoke_all_entitlements_for_ticket(&input.id)
            .await
            .ok();

        // Cascade: disconnect peers that joined via this ticket's entitlements.
        let entitlement_ids: Vec<String> = entitlements
            .iter()
            .map(|e| e.entitlement_id.clone())
            .collect();
        let mut whitelist_revoked_peers: Vec<String> = Vec::new();
        let mut sync_stopped_shares: Vec<String> = Vec::new();
        if !entitlement_ids.is_empty() {
            let affected_grants = state
                .ticket_store
                .list_grants_by_entitlement_ids(&entitlement_ids)
                .await
                .unwrap_or_default();

            for grant in &affected_grants {
                // Remove the peer grant
                state
                    .ticket_store
                    .revoke_peer_share_grant(&grant.node_id, &grant.share_id)
                    .await
                    .ok();

                // Stop the read-sync task for the affected share
                if let Ok(doc_id) = iroh_docs::NamespaceId::from_str(&grant.share_id)
                    && state.read_sync.stop_doc(&doc_id).await
                {
                    sync_stopped_shares.push(grant.share_id.clone());
                }

                // If the peer has no remaining grants, remove from whitelist
                let remaining = state
                    .ticket_store
                    .list_grants_for_node(&grant.node_id)
                    .await
                    .unwrap_or_default();
                if remaining.is_empty()
                    && let Ok(id) = iroh::EndpointId::from_str(&grant.node_id)
                {
                    state.auth.revoke(id);
                    whitelist_revoked_peers.push(grant.node_id.clone());
                }
            }

            if !affected_grants.is_empty() {
                println!(
                    "[ticket-revoke] Cascade: disconnected {} peer grant(s) for ticket {}",
                    affected_grants.len(),
                    input.id
                );
            }
        }

        // ── Dual-write: emit events ──────────────────────────────────────
        {
            use crate::domain::event_emitter::{emit, peer_event, sync_event, ticket_event};
            use crate::domain::peer_reducer::PeerEvent;
            use crate::domain::sync_reducer::SyncEvent;
            use crate::domain::ticket_reducer::TicketEvent;

            let mut events = vec![ticket_event(&input.id, TicketEvent::Revoked)];

            // Emit per-entitlement events
            for ent in &entitlements {
                events.push(ticket_event(
                    &input.id,
                    TicketEvent::EntitlementClaimed {
                        entitlement_id: ent.entitlement_id.clone(),
                        claimer_node_id: String::new(),
                    },
                ));
            }

            // Emit peer grant revocation events
            if !entitlement_ids.is_empty() {
                let affected_grants = state
                    .ticket_store
                    .list_grants_by_entitlement_ids(&entitlement_ids)
                    .await
                    .unwrap_or_default();
                for grant in &affected_grants {
                    events.push(peer_event(
                        &grant.node_id,
                        PeerEvent::GrantRevoked {
                            node_id: grant.node_id.clone(),
                            share_id: grant.share_id.clone(),
                        },
                    ));
                }

                for share_id in &sync_stopped_shares {
                    events.push(sync_event(
                        share_id,
                        SyncEvent::ReadSyncStopped {
                            share_id: share_id.clone(),
                        },
                    ));
                }

                for peer_id in &whitelist_revoked_peers {
                    events.push(peer_event(
                        peer_id,
                        PeerEvent::WhitelistRevoked {
                            node_id: peer_id.clone(),
                        },
                    ));
                }
            }

            emit(&state.ticket_store, &events).await;
        }
    }

    // Re-read to return updated state
    let updated = state
        .ticket_store
        .get_issued_by_id(&input.id)
        .await?
        .ok_or_else(|| AppError::not_found("ticket not found"))?;

    Ok(Json(IssuedTicketRecord::from(updated)))
}

#[utoipa::path(
    post,
    path = "/api/tickets/constraints",
    request_body = TicketConstraintUpdateInput,
    responses(
        (status = 200, description = "Updated ticket", body = IssuedTicketRecord),
        (status = 400, description = "Ticket not pending", body = ErrorResponse),
        (status = 404, description = "Ticket not found", body = ErrorResponse)
    )
)]
pub async fn ticket_update_constraints(
    State(state): State<Arc<AppState>>,
    Json(input): Json<TicketConstraintUpdateInput>,
) -> Result<Json<IssuedTicketRecord>, AppError> {
    let ticket = state
        .ticket_store
        .get_issued_by_id(&input.id)
        .await?
        .ok_or_else(|| AppError::not_found("ticket not found"))?;

    if ticket.status != TicketStatus::Pending {
        return Err(AppError::bad_request("can only update pending tickets"));
    }

    // Regenerate Cedar policy with new constraints
    let created_ts = chrono::DateTime::parse_from_rfc3339(&ticket.created_at)
        .map(|dt| dt.timestamp())
        .unwrap_or(0);
    let new_cedar = TicketPolicyEngine::generate_permit_policy(
        &ticket.id,
        &ticket.share_id,
        &input.constraints,
        created_ts,
    );

    let updated = state
        .ticket_store
        .update_constraints(&input.id, &input.constraints, Some(&new_cedar))
        .await?
        .ok_or_else(|| AppError::not_found("ticket not found after update"))?;

    // ── Dual-write: emit constraints updated event ───────────────────────
    {
        use crate::domain::event_emitter::{emit_one, ticket_event};
        use crate::domain::ticket_reducer::TicketEvent;

        emit_one(
            &state.ticket_store,
            ticket_event(
                &input.id,
                TicketEvent::ConstraintsUpdated {
                    new_max_uses: input.constraints.iter().find_map(|c| match c {
                        crate::ticket_policy::TicketConstraint::MaxUses { max } => Some(*max),
                        #[allow(unreachable_patterns)]
                        _ => None,
                    }),
                },
            ),
        )
        .await;
    }

    Ok(Json(IssuedTicketRecord::from(updated)))
}
