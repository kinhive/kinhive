//! Custom Iroh ALPN protocol for **foreign-ticket entitlement enforcement**.
//!
//! # Why this exists
//!
//! When a node ("joiner") joins a share via a ticket issued by a different
//! node ("owner"), the joiner's HTTP `share_join` handler cannot validate the
//! entitlement locally — the entitlement record only exists in the owner's
//! `tickets.sqlite3`.  Without a network-level check, foreign joiners could
//! present any string as `entitlementId` and the join would still succeed.
//!
//! This module provides a small request/response protocol that runs over its
//! own ALPN before the iroh-docs sync handshake:
//!
//! 1. Joiner opens a bi-directional stream to one of the ticket nodes on
//!    [`ENTITLEMENT_CLAIM_ALPN`].
//! 2. Joiner writes a JSON [`EntitlementClaimRequest`] and finishes the send
//!    side.
//! 3. Owner reads the request, validates the entitlement against its
//!    [`SqliteTicketStore`], and on success:
//!    - Atomically claims the entitlement (binds the joiner's node id).
//!    - Records a per-share peer grant in the owner's grant store.
//!    - Whitelists the joiner's node id in the owner's [`AuthHook`] so the
//!      reverse iroh-docs sync connection is accepted in Strict mode.
//! 4. Owner writes a JSON [`EntitlementClaimResponse`] and finishes its send
//!    side.
//!
//! The protocol is intentionally tiny: one request, one response, then the
//! connection closes.  No long-lived state is held server side.

use std::{io, sync::Arc};

use anyhow::{Context, Result};
use iroh::{
    Endpoint, EndpointAddr,
    endpoint::Connection,
    protocol::{AcceptError, ProtocolHandler},
};
use serde::{Deserialize, Serialize};

use crate::{auth::AuthHook, ticket_policy::TicketStatus, ticket_store::SqliteTicketStore};

/// ALPN identifier used for entitlement-claim connections.
pub const ENTITLEMENT_CLAIM_ALPN: &[u8] = b"/kinhive/entitlement-claim/1";

/// Maximum request/response payload size (bytes).
///
/// Requests carry only a ticket string (typically <2 KiB for a single-node
/// ticket) and an entitlement id; responses carry a short ack.  64 KiB is a
/// generous upper bound that prevents an unbounded read.
const MAX_PAYLOAD_BYTES: usize = 64 * 1024;

#[derive(Debug, Serialize, Deserialize)]
pub struct EntitlementClaimRequest {
    pub ticket: String,
    #[serde(rename = "entitlementId")]
    pub entitlement_id: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct EntitlementClaimResponse {
    pub ok: bool,
    #[serde(rename = "shareId", skip_serializing_if = "Option::is_none")]
    pub share_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub capability: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl EntitlementClaimResponse {
    fn ok(share_id: String, capability: &str) -> Self {
        Self {
            ok: true,
            share_id: Some(share_id),
            capability: Some(capability.to_string()),
            error: None,
        }
    }

    fn deny(reason: impl Into<String>) -> Self {
        Self {
            ok: false,
            share_id: None,
            capability: None,
            error: Some(reason.into()),
        }
    }
}

/// Server-side handler installed in the iroh router.
#[derive(Clone, Debug)]
pub struct EntitlementClaimHandler {
    ticket_store: Arc<SqliteTicketStore>,
    auth: AuthHook,
}

impl EntitlementClaimHandler {
    pub fn new(ticket_store: Arc<SqliteTicketStore>, auth: AuthHook) -> Self {
        Self { ticket_store, auth }
    }

    /// Validate + claim. Returns the response to send back.
    async fn process(
        &self,
        remote_node_id: String,
        req: EntitlementClaimRequest,
    ) -> EntitlementClaimResponse {
        // Look up the entitlement first — it uniquely identifies the issuing
        // ticket. The `ticket` string carried by the joiner is a REBUILT
        // DocTicket (space_id + source nodes parsed from the invite) and does
        // not match the issuer's stored `doc.share()` string byte-for-byte, so
        // a raw-string lookup must not gate the claim.
        let ent = match self
            .ticket_store
            .projected_entitlement_by_id(&req.entitlement_id)
            .await
        {
            Ok(Some(e)) => e,
            Ok(None) => return EntitlementClaimResponse::deny("entitlement not found"),
            Err(e) => {
                tracing::error!(error = %e, "entitlement lookup error");
                return EntitlementClaimResponse::deny("entitlement lookup failed");
            }
        };

        // Look up the issued ticket that owns the entitlement.
        let issued = match self
            .ticket_store
            .get_projected_issued_ticket(&ent.issued_ticket_id)
            .await
        {
            Ok(Some(t)) => t,
            Ok(None) => return EntitlementClaimResponse::deny("ticket not issued by this node"),
            Err(e) => {
                tracing::error!(error = %e, "ticket lookup error");
                return EntitlementClaimResponse::deny("ticket lookup failed");
            }
        };

        if matches!(issued.status, TicketStatus::Revoked | TicketStatus::Expired) {
            return EntitlementClaimResponse::deny("ticket unavailable");
        }

        // Consistency: if the claimed ticket string matches a ticket known to
        // this node, it must be the one owning the entitlement. A string that
        // matches nothing is NOT an error — the joiner rebuilds the ticket
        // string, which may differ from the stored serialization.
        if let Ok(Some(other)) = self
            .ticket_store
            .find_projected_issued_ticket_by_string(&req.ticket)
            .await
            && other.id != issued.id
        {
            return EntitlementClaimResponse::deny("entitlement does not belong to this ticket");
        }

        if matches!(ent.status, TicketStatus::Revoked | TicketStatus::Expired) {
            return EntitlementClaimResponse::deny("entitlement unavailable");
        }

        // Idempotency: if entitlement already bound to this peer, accept.
        if let Some(ref bound) = ent.grantee_node_id
            && bound != &remote_node_id
        {
            return EntitlementClaimResponse::deny("entitlement bound to a different node");
        }
        let already_bound = ent.grantee_node_id.as_deref() == Some(&remote_node_id);

        // Determine capability from the ticket.
        let capability = match issued.mode.as_str() {
            "Write" => "Write",
            _ => "Read",
        };
        let existing_grant = match self
            .ticket_store
            .projected_active_peer_grant_for_node_share(&remote_node_id, &issued.share_id)
            .await
        {
            Ok(grant) => grant,
            Err(e) => {
                tracing::error!(error = %e, "grant lookup failed");
                return EntitlementClaimResponse::deny("grant lookup failed");
            }
        };

        let peer_state = self
            .ticket_store
            .load_peer_access_state(&remote_node_id)
            .await
            .ok()
            .flatten();
        let already_whitelisted = peer_state.as_ref().is_some_and(|state| state.whitelisted);

        let mut events = Vec::new();
        if !already_bound {
            events.push(crate::domain::event_emitter::ticket_event(
                &ent.issued_ticket_id,
                crate::domain::ticket_reducer::TicketEvent::EntitlementClaimed {
                    entitlement_id: req.entitlement_id.clone(),
                    claimer_node_id: remote_node_id.clone(),
                },
            ));
            events.push(crate::domain::event_emitter::ticket_event(
                &ent.issued_ticket_id,
                crate::domain::ticket_reducer::TicketEvent::ConsumerBound {
                    consumer_peer_id: remote_node_id.clone(),
                },
            ));
        }
        if existing_grant.is_none() {
            events.push(crate::domain::event_emitter::peer_event(
                &remote_node_id,
                crate::domain::peer_reducer::PeerEvent::GrantCreated {
                    node_id: remote_node_id.clone(),
                    share_id: issued.share_id.clone(),
                    capability: capability.to_string(),
                    entitlement_id: Some(req.entitlement_id.clone()),
                },
            ));
        }
        if !already_whitelisted {
            events.push(crate::domain::event_emitter::peer_event(
                &remote_node_id,
                crate::domain::peer_reducer::PeerEvent::Whitelisted {
                    node_id: remote_node_id.clone(),
                },
            ));
        }

        if let Err(e) = crate::domain::event_emitter::emit_strict(&self.ticket_store, &events).await
        {
            tracing::error!(error = %e, "failed to persist claim events");
            return EntitlementClaimResponse::deny("claim persistence failed");
        }

        // Whitelist the joiner so the reverse iroh-docs connection is allowed
        // in Strict mode (no-op in Open mode).
        if let Ok(id) = remote_node_id.parse::<iroh::EndpointId>() {
            self.auth.allow(id);
        }

        EntitlementClaimResponse::ok(issued.share_id.clone(), capability)
    }
}

impl ProtocolHandler for EntitlementClaimHandler {
    async fn accept(&self, conn: Connection) -> Result<(), AcceptError> {
        let remote_id = conn.remote_id().to_string();

        let (mut send, mut recv) = conn
            .accept_bi()
            .await
            .map_err(|e| io::Error::other(format!("accept_bi failed: {e}")))?;

        let req_bytes = recv
            .read_to_end(MAX_PAYLOAD_BYTES)
            .await
            .map_err(|e| io::Error::other(format!("read failed: {e}")))?;

        let response = match serde_json::from_slice::<EntitlementClaimRequest>(&req_bytes) {
            Ok(req) => self.process(remote_id, req).await,
            Err(e) => EntitlementClaimResponse::deny(format!("malformed request: {e}")),
        };

        let response_bytes = serde_json::to_vec(&response)
            .map_err(|e| io::Error::other(format!("serialize response failed: {e}")))?;
        send.write_all(&response_bytes)
            .await
            .map_err(|e| io::Error::other(format!("write failed: {e}")))?;
        send.finish()
            .map_err(|e| io::Error::other(format!("finish failed: {e}")))?;

        // Keep connection open briefly so the close frame doesn't race the
        // joiner's read; iroh's QUIC stack will drop it on next drive cycle.
        let _ = conn.closed().await;
        Ok(())
    }
}

/// Client-side helper: open an entitlement-claim connection to `owner` and
/// wait for the ack.
///
/// Returns the parsed [`EntitlementClaimResponse`] from the owner.  Network or
/// parse errors are propagated as `Err`; an explicit owner-side denial is
/// returned as `Ok(EntitlementClaimResponse { ok: false, .. })` so callers can
/// distinguish "owner said no" from "could not reach owner".
pub async fn claim_entitlement_remote(
    endpoint: &Endpoint,
    owner: EndpointAddr,
    ticket: &str,
    entitlement_id: &str,
) -> Result<EntitlementClaimResponse> {
    let conn = endpoint
        .connect(owner, ENTITLEMENT_CLAIM_ALPN)
        .await
        .context("connect entitlement-claim")?;

    let (mut send, mut recv) = conn.open_bi().await.context("open_bi")?;

    let req = EntitlementClaimRequest {
        ticket: ticket.to_string(),
        entitlement_id: entitlement_id.to_string(),
    };
    let bytes = serde_json::to_vec(&req).context("serialize request")?;
    send.write_all(&bytes).await.context("write request")?;
    send.finish().context("finish send")?;

    let resp_bytes = recv
        .read_to_end(MAX_PAYLOAD_BYTES)
        .await
        .context("read response")?;
    let resp: EntitlementClaimResponse =
        serde_json::from_slice(&resp_bytes).context("deserialize response")?;

    Ok(resp)
}
