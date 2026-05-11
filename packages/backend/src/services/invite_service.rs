//! Invite service: business logic for creating Space Invites.
//!
//! A Space Invite wraps a ticket + entitlement into a compact shareable string,
//! decoupling the user-facing sharing model from iroh DocTicket internals.
//!
//! Spec: specs/authorization.md § "Directional Trust Model"

use std::sync::Arc;

use crate::AppState;
use crate::domain::space_invite::{InviteSource, SpaceInvite};
use crate::error::AppError;
use crate::services::share_service;

/// Result of creating an invite.
pub struct CreatedInvite {
    /// The compact invite string to share.
    pub invite_string: String,
    /// The entitlement ID embedded in this invite.
    pub entitlement_id: String,
    /// RFC 3339 creation timestamp.
    pub created_at: String,
    /// Optional RFC 3339 expiry timestamp.
    pub expires_at: Option<String>,
}

/// Create a Space Invite for a given space.
///
/// Internally issues a read-only ticket with a single entitlement, then wraps
/// the space ID, entitlement ID, and our node info into a compact invite string.
pub async fn create_invite(
    state: &Arc<AppState>,
    space_id: &str,
    expires_at: Option<String>,
    constraints: Option<Vec<crate::ticket_policy::TicketConstraint>>,
) -> Result<CreatedInvite, AppError> {
    // Always read-only: write capability is a separate trust concern.
    let issued =
        share_service::issue_ticket(state, space_id, "Read", expires_at, constraints, 1).await?;

    // Pick the first (and only) entitlement.
    let entitlement = issued
        .entitlements
        .first()
        .ok_or_else(|| AppError::internal("ticket issued with no entitlements"))?;

    // Build source node info from our endpoint.
    let relay_url = state
        .endpoint
        .addr()
        .relay_urls()
        .next()
        .map(|u| u.to_string());

    let invite = SpaceInvite {
        space_id: space_id.to_string(),
        entitlement_id: entitlement.entitlement_id.clone(),
        source_nodes: vec![InviteSource {
            node_id: state.our_node_id.clone(),
            relay_url,
        }],
    };

    Ok(CreatedInvite {
        invite_string: invite.to_string_repr(),
        entitlement_id: entitlement.entitlement_id.clone(),
        created_at: issued.created_at,
        expires_at: issued.expires_at,
    })
}
