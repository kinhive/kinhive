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
use crate::ticket_policy::TicketStatus;

#[utoipa::path(
    get,
    path = "/api/tickets/issued",
    responses((status = 200, description = "List issued tickets", body = [IssuedTicketRecord]))
)]
pub async fn issued_tickets_list(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<IssuedTicketRecord>>, AppError> {
    let tickets = state.ticket_store.list_projected_issued_tickets().await?;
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
        .get_projected_issued_ticket(&input.id)
        .await?
        .ok_or_else(|| AppError::not_found("ticket not found"))?;

    if matches!(ticket.status, TicketStatus::Pending | TicketStatus::Claimed) {
        use crate::domain::peer_reducer::PeerEvent;
        use crate::domain::sync_reducer::SyncEvent;
        use crate::domain::ticket_reducer::TicketEvent;
        use crate::store::event_emitter::{emit_strict, peer_event, sync_event, ticket_event};

        let entitlements = state
            .ticket_store
            .projected_entitlements_for_ticket(&input.id)
            .await
            .map_err(|e| AppError::internal(format!("entitlement projection failed: {e}")))?;
        let entitlement_ids: Vec<String> = entitlements
            .iter()
            .map(|entitlement| entitlement.entitlement_id.clone())
            .collect();
        let affected_grants = state
            .ticket_store
            .projected_peer_grants_by_entitlement_ids(&entitlement_ids)
            .await
            .map_err(|e| AppError::internal(format!("peer grant projection failed: {e}")))?;

        let mut sync_stopped_shares = std::collections::BTreeSet::new();
        let mut whitelist_revoked_peers = std::collections::BTreeSet::new();
        for grant in &affected_grants {
            sync_stopped_shares.insert(grant.share_id.clone());

            let remaining_grants = state
                .ticket_store
                .projected_peer_grants_for_node(&grant.node_id)
                .await
                .map_err(|e| AppError::internal(format!("peer grant lookup failed: {e}")))?;
            let will_have_remaining = remaining_grants.iter().any(|existing| {
                !(existing.node_id == grant.node_id && existing.share_id == grant.share_id)
            });
            if !will_have_remaining {
                whitelist_revoked_peers.insert(grant.node_id.clone());
            }
        }

        let mut events = vec![ticket_event(&input.id, TicketEvent::Revoked)];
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

        emit_strict(&state.ticket_store, &events)
            .await
            .map_err(|e| AppError::internal(format!("failed to revoke ticket: {e}")))?;

        for share_id in &sync_stopped_shares {
            if let Ok(doc_id) = crate::domain::space::SpaceId::from_str(share_id) {
                let _ = state.read_sync.stop_doc(&doc_id).await;
            }
        }
        for peer_id in &whitelist_revoked_peers {
            if let Ok(id) = iroh::EndpointId::from_str(peer_id) {
                state.auth.revoke(id);
                state.auth.disconnect_peer(&id);
            }
        }

        state
            .record_activity(
                ActivityEventKind::TicketRevoked,
                format!("Revoked ticket {}", input.id),
                Some(ticket.share_id.clone()),
                None,
                Some(input.id.clone()),
            )
            .await;
    }

    // Re-read to return updated state
    let updated = state
        .ticket_store
        .get_projected_issued_ticket(&input.id)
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
        .get_projected_issued_ticket(&input.id)
        .await?
        .ok_or_else(|| AppError::not_found("ticket not found"))?;

    if ticket.status != TicketStatus::Pending {
        return Err(AppError::bad_request("can only update pending tickets"));
    }

    // ── Dual-write: emit constraints updated event ───────────────────────
    {
        use crate::domain::ticket_reducer::TicketEvent;
        use crate::store::event_emitter::{emit_one_strict, ticket_event};

        emit_one_strict(
            &state.ticket_store,
            ticket_event(
                &input.id,
                TicketEvent::ConstraintsUpdated {
                    new_max_uses: input.constraints.iter().find_map(|c| match c {
                        crate::ticket_policy::TicketConstraint::MaxUses { max } => Some(*max),
                        #[allow(unreachable_patterns)]
                        _ => None,
                    }),
                    constraints: Some(input.constraints.clone()),
                },
            ),
        )
        .await
        .map_err(|e| AppError::internal(format!("failed to update ticket constraints: {e}")))?;
    }

    let projected = state
        .ticket_store
        .get_projected_issued_ticket(&input.id)
        .await?
        .ok_or_else(|| AppError::not_found("ticket not found after update"))?;

    Ok(Json(IssuedTicketRecord::from(projected)))
}
