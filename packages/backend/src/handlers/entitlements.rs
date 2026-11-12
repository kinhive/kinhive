//! Entitlement endpoint handlers: revoke, list.

use std::str::FromStr;
use std::sync::Arc;

use axum::{Json, extract::State};

use crate::AppState;
use crate::api_types::{
    EntitlementListQuery, EntitlementRecord, EntitlementRevokeInput, ErrorResponse,
};
use crate::error::AppError;

#[utoipa::path(
    post,
    path = "/api/entitlements/revoke",
    request_body = EntitlementRevokeInput,
    responses(
        (status = 200, description = "Revoked entitlement", body = EntitlementRecord),
        (status = 404, description = "Entitlement not found", body = ErrorResponse)
    )
)]
pub async fn entitlement_revoke(
    State(state): State<Arc<AppState>>,
    Json(input): Json<EntitlementRevokeInput>,
) -> Result<Json<EntitlementRecord>, AppError> {
    let entitlement = state
        .ticket_store
        .projected_entitlement_by_id(&input.entitlement_id)
        .await
        .map_err(|e| AppError::internal(format!("projection error: {e}")))?
        .ok_or_else(|| AppError::not_found("entitlement not found"))?;

    use crate::domain::peer_reducer::PeerEvent;
    use crate::domain::sync_reducer::SyncEvent;
    use crate::domain::ticket_reducer::TicketEvent;
    use crate::store::event_emitter::{emit_strict, peer_event, sync_event, ticket_event};

    let affected_grants = state
        .ticket_store
        .projected_peer_grants_by_entitlement_ids(std::slice::from_ref(&input.entitlement_id))
        .await
        .map_err(|e| AppError::internal(format!("peer grant projection failed: {e}")))?;

    let mut sync_stopped_shares = std::collections::BTreeSet::new();
    let mut whitelist_revoked_peers = std::collections::BTreeSet::new();
    for grant in &affected_grants {
        let node_grants = state
            .ticket_store
            .projected_peer_grants_for_node(&grant.node_id)
            .await
            .map_err(|e| AppError::internal(format!("peer grant lookup failed: {e}")))?;
        if !node_grants
            .iter()
            .any(|g| g.share_id != grant.share_id || g.node_id != grant.node_id)
        {
            whitelist_revoked_peers.insert(grant.node_id.clone());
        }

        let share_grants = state
            .ticket_store
            .projected_peer_grants_for_share(&grant.share_id)
            .await
            .map_err(|e| AppError::internal(format!("share grant lookup failed: {e}")))?;
        let share_has_other_grantees = share_grants.iter().any(|g| {
            g.node_id != grant.node_id
                && g.granted_via_entitlement_id.as_deref() != Some(&input.entitlement_id)
        });
        if !share_has_other_grantees {
            sync_stopped_shares.insert(grant.share_id.clone());
        }
    }

    let mut events = vec![ticket_event(
        &entitlement.issued_ticket_id,
        TicketEvent::EntitlementRevoked {
            entitlement_id: entitlement.entitlement_id.clone(),
        },
    )];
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
        .map_err(|e| AppError::internal(format!("failed to revoke entitlement: {e}")))?;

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

    let updated = state
        .ticket_store
        .projected_entitlement_by_id(&input.entitlement_id)
        .await?
        .ok_or_else(|| AppError::not_found("entitlement not found"))?;

    Ok(Json(EntitlementRecord::from(updated)))
}

#[utoipa::path(
    get,
    path = "/api/entitlements",
    params(("ticketId" = String, Query, description = "Ticket ID to list entitlements for")),
    responses(
        (status = 200, description = "Entitlements for ticket", body = [EntitlementRecord]),
        (status = 500, description = "Store error", body = ErrorResponse)
    )
)]
pub async fn entitlements_list(
    State(state): State<Arc<AppState>>,
    axum::extract::Query(query): axum::extract::Query<EntitlementListQuery>,
) -> Result<Json<Vec<EntitlementRecord>>, AppError> {
    let ents = state
        .ticket_store
        .projected_entitlements_for_ticket(&query.ticket_id)
        .await?;

    Ok(Json(
        ents.into_iter().map(EntitlementRecord::from).collect(),
    ))
}
