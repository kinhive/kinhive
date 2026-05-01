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
    state
        .ticket_store
        .revoke_entitlement(&input.entitlement_id)
        .await
        .map_err(|e| {
            let msg = e.to_string();
            if msg.contains("not found") {
                AppError::not_found("entitlement not found")
            } else {
                AppError::internal(format!("store error: {e}"))
            }
        })?;

    let updated = state
        .ticket_store
        .get_entitlement_by_id(&input.entitlement_id)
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
    // Expire due entitlements before listing
    state.ticket_store.expire_due_entitlements().await.ok();

    let ents = state
        .ticket_store
        .list_entitlements_for_ticket(&query.ticket_id)
        .await?;

    Ok(Json(
        ents.into_iter().map(EntitlementRecord::from).collect(),
    ))
}
