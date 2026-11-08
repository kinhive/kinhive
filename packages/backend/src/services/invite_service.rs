//! Invite service: business logic for creating and redeeming Space Invites.
//!
//! A Space Invite wraps a ticket + entitlement into a compact shareable string,
//! decoupling the user-facing sharing model from iroh DocTicket internals.
//!
//! Spec: specs/authorization.md § "Directional Trust Model"

use std::str::FromStr;
use std::sync::Arc;

use crate::AppState;
use crate::api_types::Share;
use crate::domain::space_invite::{InviteSource, SpaceInvite};
use crate::error::AppError;
use crate::services::share_service;

/// Result of creating an invite.
pub struct CreatedInvite {
    /// The compact invite string to share.
    pub invite_string: String,
    /// Edge capability the invite offers its joiner.
    pub edge_capability: crate::domain::edge_reducer::EdgeCapability,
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
    edge_capability: Option<crate::domain::edge_reducer::EdgeCapability>,
) -> Result<CreatedInvite, AppError> {
    // The transport ticket is always read-mode: a write capability is an
    // app-level edge, never a namespace secret handed to the joiner.
    let edge_capability = edge_capability.unwrap_or_default();
    let issued =
        share_service::issue_ticket(state, space_id, "Read", expires_at, constraints, 1).await?;

    // Pick the first (and only) entitlement.
    let entitlement = issued
        .entitlements
        .first()
        .ok_or_else(|| AppError::internal("ticket issued with no entitlements"))?;

    // Build source node info from our endpoint.
    let addr = state.endpoint.addr();
    let relay_url = addr.relay_urls().next().map(|u| u.to_string());
    let direct_addresses: Vec<String> = addr.ip_addrs().map(|a| a.to_string()).collect();

    if edge_capability.allows_write() {
        crate::services::reshare_service::offer_reshare_edge(
            state,
            space_id,
            edge_capability,
            Some(entitlement.entitlement_id.clone()),
        )
        .await?;
    }

    let invite = SpaceInvite {
        space_id: space_id.to_string(),
        entitlement_id: entitlement.entitlement_id.clone(),
        edge_capability,
        source_nodes: vec![InviteSource {
            node_id: state.our_node_id.clone(),
            relay_url,
            direct_addresses,
        }],
    };

    Ok(CreatedInvite {
        invite_string: invite.to_string_repr(),
        entitlement_id: entitlement.entitlement_id.clone(),
        created_at: issued.created_at,
        expires_at: issued.expires_at,
        edge_capability,
    })
}

/// Redeem a Space Invite: parse the invite, claim the entitlement remotely,
/// import the document, and join the space.
pub async fn redeem_invite(
    state: &Arc<AppState>,
    invite_string: &str,
    root_path: Option<String>,
) -> Result<Share, AppError> {
    use crate::handlers::join_pipeline::*;

    // 1. Parse the invite string
    let invite = SpaceInvite::from_string_repr(invite_string)?;

    // Check if this is a self-issued invite (source node = us).
    let is_self_join = invite
        .source_nodes
        .iter()
        .any(|src| src.node_id == state.our_node_id);

    // 2. Build EndpointAddr list from invite source nodes
    let nodes: Vec<iroh::EndpointAddr> = invite
        .source_nodes
        .iter()
        .map(|src| {
            let id = iroh::EndpointId::from_str(&src.node_id)
                .map_err(|_| AppError::bad_request("invalid node_id in invite"))?;
            let mut addr = iroh::EndpointAddr::new(id);
            if let Some(ref url) = src.relay_url {
                let relay = url
                    .parse::<iroh::RelayUrl>()
                    .map_err(|_| AppError::bad_request("invalid relay_url in invite"))?;
                addr = addr.with_relay_url(relay);
            }
            let direct: Vec<std::net::SocketAddr> = src
                .direct_addresses
                .iter()
                .filter_map(|a| a.parse().ok())
                .collect();
            for da in direct {
                addr = addr.with_ip_addr(da);
            }
            Ok(addr)
        })
        .collect::<Result<Vec<_>, AppError>>()?;

    if nodes.is_empty() {
        return Err(AppError::bad_request("invite contains no source nodes"));
    }

    // 3. Build a DocTicket with Read capability
    let namespace_id = iroh_docs::NamespaceId::from_str(&invite.space_id)
        .map_err(|_| AppError::bad_request("invalid space_id in invite"))?;
    let capability = iroh_docs::Capability::Read(namespace_id);
    let ticket = iroh_docs::DocTicket::new(capability, nodes);
    let ticket_str = ticket.to_string();

    // 4. Check if this is a local invite (issued by this node).
    //    If so, validate locally rather than attempting remote ALPN claim.
    let local_ticket =
        validate_local_ticket(state, &invite.space_id, &ticket_str, &invite.entitlement_id).await?;
    let local_entitlement = if let Some(ref lt) = local_ticket {
        // Validate entitlement first (catches cross-ticket mismatches with 403).
        let ent = validate_entitlement(state, &invite.entitlement_id, lt).await?;
        // Then block self-joins for fresh tickets. Rejoins (already_bound) are
        // allowed because they represent a consumer re-joining via the same invite.
        if is_self_join && !lt.already_bound {
            return Err(AppError::bad_request(
                "cannot join your own share (self-join)",
            ));
        }
        Some(ent)
    } else {
        None
    };

    if local_ticket.is_none() {
        // Reject self-joins on the remote path: if this node is the source,
        // attempting remote ALPN back to ourselves is nonsensical.
        if is_self_join {
            return Err(AppError::bad_request(
                "cannot join your own share (self-join)",
            ));
        }
        // Remote invite: claim entitlement via ALPN protocol
        claim_remote_entitlement(state, &ticket, &ticket_str, &invite.entitlement_id).await?;
    }

    // 5. Import ticket + start sync
    let imported = import_and_start_sync(state, ticket).await?;

    // 6. Record peer grants
    record_peer_grants(state, &imported, local_entitlement.as_ref()).await?;

    // 7. Setup root path + watcher/read-sync
    let root_path = setup_root_path(
        state.clone(),
        imported.doc.id(),
        imported.capability,
        root_path,
    )
    .await?;

    // 8. Consume local ticket (if applicable)
    let consumed_ticket_id = if let Some(ref lt) = local_ticket {
        consume_local_ticket(state, lt).await?
    } else {
        None
    };

    // 9. Finalize — record joined ticket, activity
    let share = finalize_join(
        state,
        imported.doc.id(),
        ticket_str,
        root_path,
        imported.capability,
        consumed_ticket_id,
        local_entitlement.as_ref(),
    )
    .await?;

    Ok(share)
}
