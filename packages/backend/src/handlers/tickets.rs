//! Ticket CRUD handlers: list, revoke, update constraints.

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
        state
            .ticket_store
            .revoke_all_entitlements_for_ticket(&input.id)
            .await
            .ok();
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

    Ok(Json(IssuedTicketRecord::from(updated)))
}
