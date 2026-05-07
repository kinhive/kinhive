//! Entitlement endpoint handlers: revoke, list.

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

    crate::domain::event_emitter::emit_one_strict(
        &state.ticket_store,
        crate::domain::event_emitter::ticket_event(
            &entitlement.issued_ticket_id,
            crate::domain::ticket_reducer::TicketEvent::EntitlementRevoked {
                entitlement_id: entitlement.entitlement_id.clone(),
            },
        ),
    )
    .await
    .map_err(|e| AppError::internal(format!("failed to revoke entitlement: {e}")))?;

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
