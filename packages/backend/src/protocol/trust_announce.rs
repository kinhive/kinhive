//! Trust announcement ALPN protocol.
//!
//! When peers connect, the granter can push its trust grants to the grantee.
//! This is a fire-and-forget push — the granter tells the grantee what
//! capabilities they've been granted, and the grantee stores them locally
//! for provider discovery and announcement scoping.

use std::io;
use std::sync::Arc;

use anyhow::{Context, Result};
use iroh::{
    Endpoint, EndpointAddr,
    endpoint::Connection,
    protocol::{AcceptError, ProtocolHandler},
};
use tracing::{debug, warn};

use crate::services::trust_service::{TrustAnnouncement, TrustGrantAnnouncement};
use crate::ticket_store::SqliteTicketStore;

pub const TRUST_ANNOUNCE_ALPN: &[u8] = b"/kinhive/trust-announce/1";
const MAX_PAYLOAD_BYTES: usize = 64 * 1024;

// ── Protocol Handler ─────────────────────────────────────────────────────────

/// Handles incoming trust announcements from peers.
///
/// When a peer connects on this ALPN, they send a [`TrustAnnouncement`]
/// describing what trust grants they (the granter) have issued to us
/// (the grantee). We store these in our local trust state cache.
#[derive(Clone, Debug)]
pub struct TrustAnnounceHandler {
    ticket_store: Arc<SqliteTicketStore>,
    our_node_id: String,
}

impl TrustAnnounceHandler {
    pub fn new(ticket_store: Arc<SqliteTicketStore>, our_node_id: String) -> Self {
        Self {
            ticket_store,
            our_node_id,
        }
    }

    async fn process(
        &self,
        remote_node_id: &str,
        announcement: TrustAnnouncement,
    ) -> ProcessResult {
        // The remote peer is the granter; we are the grantee.
        // Store/update their grants in our local trust state cache via events.
        let granter = remote_node_id;
        let grantee = &self.our_node_id;

        // Load current trust state for this (granter, grantee) pair.
        let stream_id = format!("trust:{granter}:{grantee}");
        let existing = self
            .ticket_store
            .load_trust_state_cache(&stream_id)
            .await
            .unwrap_or(None);

        let existing_grants = existing.map(|c| c.state.grants).unwrap_or_default();

        // Build events for new/updated/revoked grants.
        let mut events = Vec::new();

        // Announced grants: add or update.
        for grant in &announcement.grants {
            let space_id = &grant.space_id;
            let caps = &grant.capabilities;

            if let Some(existing_caps) = existing_grants.get(space_id) {
                if existing_caps != caps {
                    events.push(crate::domain::event_emitter::trust_event(
                        format!("{granter}:{grantee}"),
                        crate::domain::trust_reducer::TrustEvent::SpaceTrustUpdated {
                            granter_node_id: granter.to_string(),
                            grantee_node_id: grantee.to_string(),
                            space_id: space_id.clone(),
                            capabilities: caps.clone(),
                        },
                    ));
                }
                // Else: unchanged, skip.
            } else {
                events.push(crate::domain::event_emitter::trust_event(
                    format!("{granter}:{grantee}"),
                    crate::domain::trust_reducer::TrustEvent::SpaceTrustGranted {
                        granter_node_id: granter.to_string(),
                        grantee_node_id: grantee.to_string(),
                        space_id: space_id.clone(),
                        capabilities: caps.clone(),
                    },
                ));
            }
        }

        // Grants that exist locally but weren't announced → revoked.
        let announced_spaces: std::collections::HashSet<&str> = announcement
            .grants
            .iter()
            .map(|g| g.space_id.as_str())
            .collect();
        for space_id in existing_grants.keys() {
            if !announced_spaces.contains(space_id.as_str()) {
                events.push(crate::domain::event_emitter::trust_event(
                    format!("{granter}:{grantee}"),
                    crate::domain::trust_reducer::TrustEvent::SpaceTrustRevoked {
                        granter_node_id: granter.to_string(),
                        grantee_node_id: grantee.to_string(),
                        space_id: space_id.clone(),
                    },
                ));
            }
        }

        if events.is_empty() {
            return ProcessResult {
                grants_added: 0,
                grants_updated: 0,
                grants_revoked: 0,
            };
        }

        let grants_added = events
            .iter()
            .filter(|e| {
                matches!(
                    e,
                    crate::domain::events::DomainEvent::Trust {
                        event: crate::domain::trust_reducer::TrustEvent::SpaceTrustGranted { .. },
                        ..
                    }
                )
            })
            .count();
        let grants_updated = events
            .iter()
            .filter(|e| {
                matches!(
                    e,
                    crate::domain::events::DomainEvent::Trust {
                        event: crate::domain::trust_reducer::TrustEvent::SpaceTrustUpdated { .. },
                        ..
                    }
                )
            })
            .count();
        let grants_revoked = events
            .iter()
            .filter(|e| {
                matches!(
                    e,
                    crate::domain::events::DomainEvent::Trust {
                        event: crate::domain::trust_reducer::TrustEvent::SpaceTrustRevoked { .. },
                        ..
                    }
                )
            })
            .count();

        if let Err(e) = crate::domain::event_emitter::emit_strict(&self.ticket_store, &events).await
        {
            warn!(error = %e, granter = granter, "failed to persist trust announcement events");
            return ProcessResult {
                grants_added: 0,
                grants_updated: 0,
                grants_revoked: 0,
            };
        }

        ProcessResult {
            grants_added,
            grants_updated,
            grants_revoked,
        }
    }
}

struct ProcessResult {
    grants_added: usize,
    grants_updated: usize,
    grants_revoked: usize,
}

impl ProtocolHandler for TrustAnnounceHandler {
    async fn accept(&self, conn: Connection) -> Result<(), AcceptError> {
        let remote_id = conn.remote_id().to_string();

        let (mut _send, mut recv) = conn
            .accept_bi()
            .await
            .map_err(|e| io::Error::other(format!("accept_bi failed: {e}")))?;

        let req_bytes = recv
            .read_to_end(MAX_PAYLOAD_BYTES)
            .await
            .map_err(|e| io::Error::other(format!("read failed: {e}")))?;

        match serde_json::from_slice::<TrustAnnouncement>(&req_bytes) {
            Ok(announcement) => {
                let grant_count = announcement.grants.len();
                let result = self.process(&remote_id, announcement).await;
                debug!(
                    remote = %remote_id,
                    announced = grant_count,
                    added = result.grants_added,
                    updated = result.grants_updated,
                    revoked = result.grants_revoked,
                    "processed trust announcement"
                );
            }
            Err(e) => {
                warn!(
                    remote = %remote_id,
                    error = %e,
                    "malformed trust announcement"
                );
            }
        }

        // No response needed — fire and forget.
        let _ = conn.closed().await;
        Ok(())
    }
}

// ── Client helper ────────────────────────────────────────────────────────────

/// Push our trust grants for a specific peer to them.
///
/// Connects to the peer on the trust-announce ALPN and sends a
/// [`TrustAnnouncement`] with the grants we've issued to them.
pub async fn announce_trust_to_peer(
    endpoint: &Endpoint,
    peer_addr: EndpointAddr,
    grants: &[TrustGrantAnnouncement],
) -> Result<()> {
    let announcement = TrustAnnouncement {
        grants: grants.to_vec(),
    };

    let conn = endpoint
        .connect(peer_addr, TRUST_ANNOUNCE_ALPN)
        .await
        .context("connect trust-announce")?;

    let (mut send, _recv) = conn.open_bi().await.context("open_bi")?;

    let bytes = serde_json::to_vec(&announcement).context("serialize announcement")?;
    send.write_all(&bytes).await.context("write announcement")?;
    send.finish().context("finish send")?;

    Ok(())
}
