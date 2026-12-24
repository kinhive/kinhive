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
//!    - Claims the entitlement (binds the joiner's node id), serialized per
//!      issued ticket so a racing claimant is denied instead of double-bound.
//!    - Records a per-share peer grant in the owner's grant store.
//!    - Whitelists the joiner's node id in the owner's [`AuthHook`] so the
//!      reverse iroh-docs sync connection is accepted in Strict mode.
//! 4. Owner writes a JSON [`EntitlementClaimResponse`] and finishes its send
//!    side.
//!
//! The protocol is intentionally tiny: one request, one response, then the
//! connection closes.  No per-connection state is held server side.

use std::{io, sync::Arc, time::Duration};

use anyhow::{Context, Result};
use iroh::{
    Endpoint, EndpointAddr,
    endpoint::{Connection, VarInt},
    protocol::{AcceptError, ProtocolHandler},
};
use serde::{Deserialize, Serialize};

use super::claim_locks::ClaimLocks;
use crate::services::space_v2::SpaceV2Service;
use crate::{
    auth::AuthHook,
    domain::grant_reducer::GrantEvent,
    services::window_service::{self, GrantLocks, IssuerContext},
    store::deny_snapshot::DenySnapshot,
    ticket_policy::{TicketPolicyEngine, TicketStatus},
    ticket_store::SqliteTicketStore,
};
use iroh::SecretKey;

/// ALPN identifier used for entitlement-claim connections.
pub const ENTITLEMENT_CLAIM_ALPN: &[u8] = b"/kinhive/entitlement-claim/1";

/// Maximum request/response payload size (bytes).
///
/// Requests carry only a ticket string (typically <2 KiB for a single-node
/// ticket) and an entitlement id; responses carry a short ack.  64 KiB is a
/// generous upper bound that prevents an unbounded read.
const MAX_PAYLOAD_BYTES: usize = 64 * 1024;

/// Upper bound on stream setup, request read and response write per connection.
const STREAM_IO_TIMEOUT: Duration = Duration::from_secs(10);

/// How long the handler keeps the connection open after replying, so the close
/// frame does not race the joiner's read.
const CLOSE_GRACE: Duration = Duration::from_secs(2);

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
    /// Capability of the re-share edge this invite offered, when it offered one.
    /// The transport capability above stays Read regardless.
    #[serde(rename = "edgeCapability", skip_serializing_if = "Option::is_none")]
    pub edge_capability: Option<String>,
    /// The grant's newest owned window, postcard-encoded and hex-encoded.
    ///
    /// An older joiner ignores the unknown field, so the claim path stays
    /// compatible in both directions.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub window: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Encodes a window for the claim response: postcard bytes as lowercase hex.
pub fn encode_window(window: &kinhive_protocol::OwnedWindow) -> Option<String> {
    kinhive_protocol::encode_window_hex(window)
}

/// Decodes a window a claim response carried.
pub fn decode_window(encoded: &str) -> Option<kinhive_protocol::OwnedWindow> {
    kinhive_protocol::decode_window_hex(encoded)
}

impl EntitlementClaimResponse {
    fn ok(share_id: String, capability: &str, edge_capability: Option<String>) -> Self {
        Self {
            ok: true,
            share_id: Some(share_id),
            capability: Some(capability.to_string()),
            edge_capability,
            window: None,
            error: None,
        }
    }

    fn deny(reason: impl Into<String>) -> Self {
        Self {
            ok: false,
            share_id: None,
            capability: None,
            edge_capability: None,
            window: None,
            error: Some(reason.into()),
        }
    }
}

/// The app-side stores a claim needs to mint and deliver the cycle-0 window.
#[derive(Clone)]
pub struct WindowIssuing {
    pub deny: Arc<DenySnapshot>,
    pub docs: Arc<iroh_docs::api::DocsApi>,
    pub device: SecretKey,
    pub locks: GrantLocks,
    /// The owned v2 Space service, when this node serves v2 Spaces.
    pub space_v2: Option<Arc<crate::services::space_v2::SpaceV2Service>>,
}

/// Server-side handler installed in the iroh router.
#[derive(Clone)]
pub struct EntitlementClaimHandler {
    ticket_store: Arc<SqliteTicketStore>,
    auth: AuthHook,
    policy_engine: Arc<TicketPolicyEngine>,
    /// Per-issued-ticket claim locks, keyed by ticket id.
    claim_locks: ClaimLocks,
    /// Attached in production: mints and delivers the cycle-0 window.
    window_issuing: Option<WindowIssuing>,
    /// The owned v2 Space service, when this node serves v2 Spaces.
    space_v2: Option<Arc<crate::services::space_v2::SpaceV2Service>>,
}

impl std::fmt::Debug for EntitlementClaimHandler {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EntitlementClaimHandler")
            .field("ticket_store", &self.ticket_store)
            .field("auth", &self.auth)
            .finish_non_exhaustive()
    }
}

impl EntitlementClaimHandler {
    pub fn new(
        ticket_store: Arc<SqliteTicketStore>,
        auth: AuthHook,
        policy_engine: Arc<TicketPolicyEngine>,
    ) -> Self {
        Self {
            ticket_store,
            auth,
            policy_engine,
            claim_locks: ClaimLocks::default(),
            window_issuing: None,
            space_v2: None,
        }
    }

    /// Attaches the owned v2 Space service.
    pub fn with_space_v2(mut self, v2: Arc<crate::services::space_v2::SpaceV2Service>) -> Self {
        self.space_v2 = Some(v2);
        self
    }

    /// Attaches the stores that mint and deliver the cycle-0 window.
    pub fn with_window_issuing(mut self, issuing: WindowIssuing) -> Self {
        self.window_issuing = Some(issuing);
        self
    }

    /// Number of per-ticket claim locks currently held live.
    ///
    /// An entry exists only while a claim on its ticket holds the lock, so a
    /// settled handler reports zero however many tickets it has served.
    /// Test-support accessor, like [`Self::process`].
    pub fn live_claim_locks(&self) -> usize {
        self.claim_locks.count()
    }

    /// Validate + claim. Returns the response to send back.
    ///
    /// Public so tests can drive the claim critical section concurrently.
    pub async fn process(
        &self,
        remote_node_id: String,
        req: EntitlementClaimRequest,
    ) -> EntitlementClaimResponse {
        // The claim is a check-then-act sequence (bind grantee, consume
        // use-count, create grant), so it must run serialized per issued
        // ticket: a racing second node must not slip between the projection
        // reads and the event emission. The lookup below only resolves the
        // lock key — every input is re-read under the lock.
        let ticket_key = match self
            .ticket_store
            .projected_entitlement_by_id(&req.entitlement_id)
            .await
        {
            Ok(Some(ent)) => ent.issued_ticket_id,
            Ok(None) => return EntitlementClaimResponse::deny("entitlement not found"),
            Err(e) => {
                tracing::error!(error = %e, "entitlement lookup error");
                return EntitlementClaimResponse::deny("entitlement lookup failed");
            }
        };
        let ticket_lock = self.claim_locks.acquire(&ticket_key);
        let _claim_guard = ticket_lock.lock().await;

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
        let already_bound = ent.grantee_node_id.as_deref() == Some(&remote_node_id);
        if matches!(issued.status, TicketStatus::Claimed) && !already_bound {
            return EntitlementClaimResponse::deny("ticket already claimed");
        }

        match self
            .ticket_store
            .find_projected_issued_ticket_by_string(&req.ticket)
            .await
        {
            Ok(Some(other)) if other.id != issued.id => {
                return EntitlementClaimResponse::deny(
                    "entitlement does not belong to this ticket",
                );
            }
            Ok(_) => {}
            Err(e) => {
                tracing::error!(error = %e, "ticket string lookup error");
                return EntitlementClaimResponse::deny("ticket lookup failed");
            }
        }

        if matches!(ent.status, TicketStatus::Revoked) {
            return EntitlementClaimResponse::deny("entitlement unavailable");
        }

        // A never-claimed entitlement is redeemable only until its link deadline.
        // The projection already reads such a row as expired; naming the link
        // keeps the deny reason distinct from an access expiry.
        if ent.grantee_node_id.is_none() && is_past_deadline(ent.link_expires_at.as_deref()) {
            return EntitlementClaimResponse::deny("invite link expired");
        }

        if matches!(ent.status, TicketStatus::Expired) {
            return EntitlementClaimResponse::deny("entitlement unavailable");
        }

        // Idempotency: if entitlement already bound to this peer, accept.
        if let Some(ref bound) = ent.grantee_node_id
            && bound != &remote_node_id
        {
            return EntitlementClaimResponse::deny("entitlement bound to a different node");
        }

        // Spec: specs/authorization.md § "Entitlement Claim Flow" steps 4-5
        // [AUTH-003, AUTH-019] — a remote claim passes the same two gates as a
        // local join: first the issued ticket's own policy, judged against the
        // projected consumer count read under the claim lock above, then the
        // entitlement's policy. A re-claim by an already bound consumer is
        // idempotent: it is judged with `useCount = 0`.
        let consumer_bindings = match self
            .ticket_store
            .projected_consumer_bindings(&issued.id)
            .await
        {
            Ok(bindings) => bindings,
            Err(e) => {
                tracing::error!(error = %e, "consumer binding lookup error");
                return EntitlementClaimResponse::deny("ticket policy lookup failed");
            }
        };
        let ticket_decision = self.policy_engine.evaluate_ticket_claim(
            &issued.id,
            &issued.share_id,
            issued.cedar_policy.as_deref(),
            consumer_bindings.len() as u64,
            consumer_bindings.contains(&remote_node_id),
            chrono::Utc::now().timestamp(),
        );
        if !ticket_decision.allowed {
            return EntitlementClaimResponse::deny("ticket policy denied");
        }

        if let Some(ref cedar_policy) = ent.cedar_policy {
            let ctx = crate::ticket_policy::JoinContext {
                current_timestamp: chrono::Utc::now().timestamp(),
                use_count: if already_bound { 0 } else { ent.use_count },
            };
            let decision = self.policy_engine.evaluate_entitlement_join(
                &ent.entitlement_id,
                &issued.share_id,
                cedar_policy,
                &ctx,
            );
            if !decision.allowed {
                return EntitlementClaimResponse::deny("entitlement policy denied");
            }
        }

        // Determine capability from the ticket.
        let capability = match issued.mode.as_str() {
            "Write" => "Write",
            "Fetch" => "Fetch",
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

        // An invite minted with an edge capability records its offer against
        // the entitlement; claiming that entitlement binds the edge to the
        // claimant. The transport capability stays Read.
        let edge_offer = match self
            .ticket_store
            .edge_for_entitlement(&ent.entitlement_id)
            .await
        {
            Ok(edge) => edge,
            Err(e) => {
                tracing::warn!(error = %e, "edge offer lookup failed; claiming without an edge");
                None
            }
        };

        let mut events = Vec::new();
        let mut created_grant: Option<String> = None;
        if let Some(edge) = &edge_offer
            && edge.active
            && edge.grantee_node_id.is_none()
        {
            events.push(crate::store::event_emitter::edge_event(
                edge.edge_id.clone(),
                crate::domain::edge_reducer::EdgeEvent::EdgeBound {
                    edge_id: edge.edge_id.clone(),
                    grantee_node_id: remote_node_id.clone(),
                },
            ));
        }
        if !already_bound {
            events.push(crate::store::event_emitter::ticket_event(
                &ent.issued_ticket_id,
                crate::domain::ticket_reducer::TicketEvent::EntitlementClaimed {
                    entitlement_id: req.entitlement_id.clone(),
                    claimer_node_id: remote_node_id.clone(),
                },
            ));
            events.push(crate::store::event_emitter::ticket_event(
                &ent.issued_ticket_id,
                crate::domain::ticket_reducer::TicketEvent::ConsumerBound {
                    consumer_peer_id: remote_node_id.clone(),
                },
            ));
        }
        // GrantCreated is emitted only for the binding winner: the claim is
        // serialized and losers are denied above, and a re-claim by the bound
        // node creates the grant only if it does not exist yet.
        if existing_grant.is_none() {
            let grant_id = window_service::new_grant_id();
            events.push(crate::store::event_emitter::peer_event(
                &remote_node_id,
                crate::domain::peer_reducer::PeerEvent::GrantCreated {
                    node_id: remote_node_id.clone(),
                    share_id: issued.share_id.clone(),
                    capability: capability.to_string(),
                    entitlement_id: Some(req.entitlement_id.clone()),
                    grant_id: grant_id.clone(),
                    epoch: 0,
                },
            ));
            events.push(window_service::grant_event(
                &grant_id,
                GrantEvent::Created {
                    node_id: remote_node_id.clone(),
                    share_id: issued.share_id.clone(),
                    capability: capability.to_string(),
                    entitlement_id: Some(req.entitlement_id.clone()),
                    epoch: 0,
                    write_scope: None,
                },
            ));
            created_grant = Some(grant_id);
        }
        if !already_whitelisted {
            events.push(crate::store::event_emitter::peer_event(
                &remote_node_id,
                crate::domain::peer_reducer::PeerEvent::Whitelisted {
                    node_id: remote_node_id.clone(),
                },
            ));
        }

        if let Err(e) = crate::store::event_emitter::emit_strict(&self.ticket_store, &events).await
        {
            tracing::error!(error = %e, "failed to persist claim events");
            return EntitlementClaimResponse::deny("claim persistence failed");
        }

        // Whitelist the joiner so the reverse iroh-docs connection is allowed
        // in Strict mode (no-op in Open mode).
        if let Ok(id) = remote_node_id.parse::<iroh::EndpointId>() {
            self.auth.allow(id);
        }

        // A re-invited node clears its byte-plane deny entry before the new
        // window can reach it (the head is signed without the node's hash).
        if let Some(issuing) = self.window_issuing.as_ref() {
            let v2 = self.space_v2.as_deref().or(issuing.space_v2.as_deref());
            if let Some(space_v2) = v2
                && space_v2.is_v2(&issued.share_id)
                && let Ok(node) = remote_node_id.parse::<iroh::EndpointId>()
            {
                let now = crate::services::window_service::now_secs();
                if let Err(error) = SpaceV2Service::readmit_node(
                    space_v2,
                    &self.ticket_store,
                    &issuing.device,
                    &issued.share_id,
                    node,
                    now,
                )
                .await
                {
                    tracing::warn!(%error, "v2 readmission head failed");
                }
            }
        }

        let window = self
            .cycle_zero_window(
                &issued.share_id,
                created_grant.as_deref(),
                existing_grant.as_ref(),
            )
            .await;
        let mut response = EntitlementClaimResponse::ok(
            issued.share_id.clone(),
            capability,
            edge_offer.map(|edge| edge.capability.as_str().to_string()),
        );
        response.window = window.as_ref().and_then(encode_window);
        response
    }

    /// The window a claim returns: the cycle-0 window a fresh grant mints, or
    /// the newest window of an existing grant. `None` when this node cannot
    /// issue.
    async fn cycle_zero_window(
        &self,
        share_id: &str,
        created_grant: Option<&str>,
        existing_grant: Option<&crate::peer_grant_store::StoredPeerGrant>,
    ) -> Option<kinhive_protocol::OwnedWindow> {
        let issuing = self.window_issuing.as_ref()?;
        let grant_id = created_grant
            .map(str::to_owned)
            .or_else(|| existing_grant.map(|grant| grant.grant_id.clone()))
            .filter(|grant_id| !grant_id.is_empty())?;
        window_service::register_grant(&issuing.deny, &grant_id, 0);
        let context = IssuerContext {
            store: &self.ticket_store,
            docs: &issuing.docs,
            device: &issuing.device,
        };
        // An owned v2 Space signs its windows with the `K` in the key store.
        let v2 = self.space_v2.as_ref().or(issuing.space_v2.as_ref());
        if let Some(v2) = v2
            && v2.is_v2(share_id)
        {
            let key = v2.k_secret(share_id).ok().flatten()?;
            if created_grant.is_some() {
                let record = self
                    .ticket_store
                    .materialize_grant(&grant_id)
                    .await
                    .ok()??;
                return match window_service::ensure_cycle_zero_with_key(
                    &context,
                    &issuing.locks,
                    &record,
                    key,
                    window_service::now_secs(),
                )
                .await
                {
                    Ok(window) => window,
                    Err(error) => {
                        tracing::error!(%error, "v2 cycle-0 window issuance failed");
                        None
                    }
                };
            }
            return match window_service::newest_window(&self.ticket_store, &grant_id).await {
                Ok(window) => window,
                Err(error) => {
                    tracing::error!(%error, "window lookup failed");
                    None
                }
            };
        }
        if created_grant.is_some() {
            let record = self
                .ticket_store
                .materialize_grant(&grant_id)
                .await
                .ok()??;
            match window_service::ensure_cycle_zero(
                &context,
                &issuing.locks,
                &record,
                window_service::now_secs(),
            )
            .await
            {
                Ok(window) => window,
                Err(error) => {
                    tracing::error!(%error, "cycle-0 window issuance failed");
                    None
                }
            }
        } else {
            match window_service::newest_window(&self.ticket_store, &grant_id).await {
                Ok(window) => window,
                Err(error) => {
                    tracing::error!(%error, "window lookup failed");
                    None
                }
            }
        }
    }
}

impl ProtocolHandler for EntitlementClaimHandler {
    async fn accept(&self, conn: Connection) -> Result<(), AcceptError> {
        let remote_id = conn.remote_id().to_string();

        let (mut send, mut recv) = match tokio::time::timeout(STREAM_IO_TIMEOUT, conn.accept_bi())
            .await
        {
            Ok(Ok(streams)) => streams,
            Ok(Err(e)) => return Err(io::Error::other(format!("accept_bi failed: {e}")).into()),
            Err(_) => {
                conn.close(VarInt::from_u32(408), b"request timeout");
                return Err(io::Error::new(io::ErrorKind::TimedOut, "accept_bi timed out").into());
            }
        };

        let req_bytes = match tokio::time::timeout(
            STREAM_IO_TIMEOUT,
            recv.read_to_end(MAX_PAYLOAD_BYTES),
        )
        .await
        {
            Ok(Ok(bytes)) => bytes,
            Ok(Err(e)) => return Err(io::Error::other(format!("read failed: {e}")).into()),
            Err(_) => {
                conn.close(VarInt::from_u32(408), b"request timeout");
                return Err(io::Error::new(io::ErrorKind::TimedOut, "read timed out").into());
            }
        };

        let response = match serde_json::from_slice::<EntitlementClaimRequest>(&req_bytes) {
            Ok(req) => self.process(remote_id, req).await,
            Err(e) => EntitlementClaimResponse::deny(format!("malformed request: {e}")),
        };

        let response_bytes = serde_json::to_vec(&response)
            .map_err(|e| io::Error::other(format!("serialize response failed: {e}")))?;
        match tokio::time::timeout(STREAM_IO_TIMEOUT, send.write_all(&response_bytes)).await {
            Ok(Ok(())) => {}
            Ok(Err(e)) => return Err(io::Error::other(format!("write failed: {e}")).into()),
            Err(_) => {
                conn.close(VarInt::from_u32(408), b"request timeout");
                return Err(io::Error::new(io::ErrorKind::TimedOut, "write timed out").into());
            }
        }
        send.finish()
            .map_err(|e| io::Error::other(format!("finish failed: {e}")))?;

        // Keep connection open briefly so the close frame doesn't race the
        // joiner's read, then close explicitly if the peer keeps it open.
        if tokio::time::timeout(CLOSE_GRACE, conn.closed())
            .await
            .is_err()
        {
            conn.close(VarInt::from_u32(0), b"done");
        }
        Ok(())
    }
}

/// Whether a deadline timestamp (RFC 3339) has been reached.
pub(crate) fn is_past_deadline(deadline: Option<&str>) -> bool {
    deadline
        .and_then(|raw| chrono::DateTime::parse_from_rfc3339(raw).ok())
        .is_some_and(|deadline| chrono::Utc::now() >= deadline.with_timezone(&chrono::Utc))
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

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use super::*;
    use crate::domain::ticket_reducer::TicketEvent;
    use crate::store::event_emitter::{emit_strict, ticket_event};
    use crate::store::event_store::EventRecord;
    use crate::ticket_policy::{TicketPolicyEngine, default_constraints};

    const SHARE_ID: &str = "share-1";
    const TICKET_ID: &str = "ticket-1";
    const ENTITLEMENT_ID: &str = "entitlement-1";
    const TICKET_STRING: &str = "ticket-string";

    struct Fixture {
        handler: EntitlementClaimHandler,
        store: Arc<SqliteTicketStore>,
        _dir: tempfile::TempDir,
    }

    fn rfc3339(offset_secs: i64) -> String {
        (chrono::Utc::now() + chrono::Duration::seconds(offset_secs)).to_rfc3339()
    }

    impl Fixture {
        async fn with_deadlines(link_expires_at: Option<&str>, expires_at: Option<&str>) -> Self {
            Self::with_deadlines_and_uses(link_expires_at, expires_at, 1).await
        }

        async fn with_deadlines_and_uses(
            link_expires_at: Option<&str>,
            expires_at: Option<&str>,
            max_uses: u64,
        ) -> Self {
            let dir = tempfile::tempdir().expect("temp dir");
            let store = Arc::new(
                SqliteTicketStore::load(dir.path().join("tickets.sqlite3"))
                    .await
                    .expect("store init"),
            );
            let created_at = chrono::Utc::now().to_rfc3339();
            let created_ts = chrono::DateTime::parse_from_rfc3339(&created_at)
                .expect("created at")
                .timestamp();
            let constraints = default_constraints();
            let cedar_policy = TicketPolicyEngine::generate_permit_policy(
                TICKET_ID,
                SHARE_ID,
                &constraints,
                created_ts,
            );
            let events = vec![
                ticket_event(
                    TICKET_ID,
                    TicketEvent::Issued {
                        ticket_id: TICKET_ID.into(),
                        share_id: SHARE_ID.into(),
                        mode: "Read".into(),
                        ticket: TICKET_STRING.into(),
                        created_at,
                        expires_at: expires_at.map(str::to_string),
                        link_expires_at: link_expires_at.map(str::to_string),
                        constraints,
                        cedar_policy: Some(cedar_policy),
                        entitlement_count: 1,
                        max_uses_per_entitlement: max_uses,
                    },
                ),
                ticket_event(
                    TICKET_ID,
                    TicketEvent::EntitlementCreated {
                        entitlement_id: ENTITLEMENT_ID.into(),
                        max_uses,
                        link_expires_at: link_expires_at.map(str::to_string),
                    },
                ),
            ];
            emit_strict(&store, &events).await.expect("seed events");
            let handler = EntitlementClaimHandler::new(
                store.clone(),
                AuthHook::new(),
                Arc::new(TicketPolicyEngine::new().expect("policy engine")),
            );
            Self {
                handler,
                store,
                _dir: dir,
            }
        }

        async fn claim(&self, node_id: &str) -> EntitlementClaimResponse {
            self.handler
                .process(
                    node_id.to_string(),
                    EntitlementClaimRequest {
                        ticket: TICKET_STRING.into(),
                        entitlement_id: ENTITLEMENT_ID.into(),
                    },
                )
                .await
        }

        async fn entitlement(&self) -> crate::entitlement_store::StoredEntitlement {
            self.store
                .projected_entitlement_by_id(ENTITLEMENT_ID)
                .await
                .expect("projection")
                .expect("entitlement")
        }

        async fn seed_claim(&self, node_id: &str) {
            emit_strict(
                &self.store,
                &[ticket_event(
                    TICKET_ID,
                    TicketEvent::EntitlementClaimed {
                        entitlement_id: ENTITLEMENT_ID.into(),
                        claimer_node_id: node_id.into(),
                    },
                )],
            )
            .await
            .expect("seed claim");
        }
    }

    /// Spec: specs/ticket-lifecycle.md § "Invite Link Lifetime" [TLC-004]
    #[tokio::test]
    async fn claim_after_link_deadline_is_denied() {
        let fixture = Fixture::with_deadlines(Some(&rfc3339(-60)), None).await;

        let response = fixture.claim("peer-a").await;

        assert!(!response.ok, "a lapsed link must be refused");
        assert_eq!(response.error.as_deref(), Some("invite link expired"));
        let entitlement = fixture.entitlement().await;
        assert!(
            entitlement.grantee_node_id.is_none(),
            "a denied claim must not bind the entitlement"
        );
    }

    /// Spec: specs/ticket-lifecycle.md § "Invite Link Lifetime"
    #[tokio::test]
    async fn claim_before_link_deadline_survives_the_deadline_once_claimed() {
        let fixture = Fixture::with_deadlines(Some(&rfc3339(5)), Some(&rfc3339(3600))).await;

        let first = fixture.claim("peer-a").await;
        assert!(first.ok, "a claim inside the link window must pass");

        tokio::time::sleep(Duration::from_secs(6)).await;

        let second = fixture.claim("peer-a").await;
        assert!(
            second.ok,
            "a claimed entitlement ignores the link deadline: {:?}",
            second.error
        );
        assert_eq!(
            fixture.entitlement().await.grantee_node_id.as_deref(),
            Some("peer-a")
        );
    }

    /// Spec: specs/ticket-lifecycle.md § "Invite Link Lifetime" [TLC-004]
    #[tokio::test]
    async fn a_bound_multi_use_entitlement_keeps_its_access_after_the_link_lapses() {
        let fixture =
            Fixture::with_deadlines_and_uses(Some(&rfc3339(-60)), Some(&rfc3339(3600)), 3).await;
        fixture.seed_claim("peer-a").await;

        let entitlement = fixture.entitlement().await;
        assert_eq!(
            entitlement.status,
            TicketStatus::Pending,
            "a partially used invite stays redeemable by its bound grantee"
        );

        let response = fixture.claim("peer-a").await;
        assert!(
            response.ok,
            "the link clock must not deny the bound grantee: {:?}",
            response.error
        );
    }

    /// Spec: specs/ticket-lifecycle.md § "Invite Link Lifetime"
    #[tokio::test]
    async fn legacy_issued_event_without_link_deadline_claims_unchanged() {
        let dir = tempfile::tempdir().expect("temp dir");
        let store = Arc::new(
            SqliteTicketStore::load(dir.path().join("tickets.sqlite3"))
                .await
                .expect("store init"),
        );
        let created_at = chrono::Utc::now().to_rfc3339();
        let created_ts = chrono::DateTime::parse_from_rfc3339(&created_at)
            .expect("created at")
            .timestamp();
        let cedar_policy = TicketPolicyEngine::generate_permit_policy(
            TICKET_ID,
            SHARE_ID,
            &default_constraints(),
            created_ts,
        );
        // Payload shape written before invites had a lifetime of their own.
        let issued = serde_json::json!({
            "Issued": {
                "ticket_id": TICKET_ID,
                "share_id": SHARE_ID,
                "mode": "Read",
                "ticket": TICKET_STRING,
                "created_at": created_at,
                "expires_at": null,
                "constraints": [{"type": "max_uses", "max": 1}],
                "cedar_policy": cedar_policy,
                "entitlement_count": 1,
                "max_uses_per_entitlement": 1,
            }
        });
        let stored = store
            .append_events(&[
                EventRecord {
                    stream_id: format!("ticket:{TICKET_ID}"),
                    event_type: "TicketIssued".into(),
                    payload: issued.to_string(),
                    metadata: None,
                },
                EventRecord {
                    stream_id: format!("ticket:{TICKET_ID}"),
                    event_type: "EntitlementCreated".into(),
                    payload: serde_json::json!({
                        "EntitlementCreated": {
                            "entitlement_id": ENTITLEMENT_ID,
                            "max_uses": 1,
                        }
                    })
                    .to_string(),
                    metadata: None,
                },
            ])
            .await
            .expect("append legacy events");
        store
            .refresh_projection_caches_for_events(&stored)
            .await
            .expect("project legacy events");

        let ticket = store
            .get_projected_issued_ticket(TICKET_ID)
            .await
            .expect("projection")
            .expect("ticket");
        assert_eq!(ticket.link_expires_at, None);
        assert_eq!(
            store
                .projected_entitlement_by_id(ENTITLEMENT_ID)
                .await
                .expect("projection")
                .expect("entitlement")
                .link_expires_at,
            None
        );

        let handler = EntitlementClaimHandler::new(
            store.clone(),
            AuthHook::new(),
            Arc::new(TicketPolicyEngine::new().expect("policy engine")),
        );
        let response = handler
            .process(
                "peer-a".to_string(),
                EntitlementClaimRequest {
                    ticket: TICKET_STRING.into(),
                    entitlement_id: ENTITLEMENT_ID.into(),
                },
            )
            .await;
        assert!(
            response.ok,
            "legacy invites claim as before: {:?}",
            response.error
        );
    }
}
