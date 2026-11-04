//! Content availability announcement ALPN protocol.
//!
//! After a peer downloads a blob it can announce its availability to other
//! connected peers so they add it to their `ContentProviderRegistry`.
//! Announcements are fire-and-forget: the sender writes a JSON payload and
//! finishes the stream without waiting for a response.

use std::io;
use std::sync::Arc;

use anyhow::{Context, Result};
use iroh::{
    Endpoint, EndpointAddr,
    endpoint::Connection,
    protocol::{AcceptError, ProtocolHandler},
};
use tracing::{debug, warn};

use crate::store::content_provider_registry::ContentProviderRegistry;
use crate::store::ticket_store::SqliteTicketStore;

pub const CONTENT_ANNOUNCE_ALPN: &[u8] = b"/kinhive/content-announce/1";
const MAX_PAYLOAD_BYTES: usize = 256 * 1024; // 256 KB — batch of hashes

// ── Wire Types ───────────────────────────────────────────────────────────────

/// Batch announcement: "I now have these blobs available for the given space."
#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct ContentAnnouncement {
    pub space_id: String,
    pub content_hashes: Vec<String>,
}

// ── Protocol Handler (receiver) ──────────────────────────────────────────────

/// Handles incoming content announcements from peers.
///
/// When a peer connects on [`CONTENT_ANNOUNCE_ALPN`] it sends a
/// [`ContentAnnouncement`].  We register the sender as a provider for each
/// announced hash in our local [`ContentProviderRegistry`] — but only for
/// Spaces we hold a trust grant in (see [`holds_space_grant`]); an
/// announcement for any other Space is dropped.
#[derive(Clone, Debug)]
pub struct ContentAnnounceHandler {
    content_providers: ContentProviderRegistry,
    ticket_store: Arc<SqliteTicketStore>,
    our_node_id: String,
}

impl ContentAnnounceHandler {
    pub fn new(
        content_providers: ContentProviderRegistry,
        ticket_store: Arc<SqliteTicketStore>,
        our_node_id: String,
    ) -> Self {
        Self {
            content_providers,
            ticket_store,
            our_node_id,
        }
    }
}

impl ProtocolHandler for ContentAnnounceHandler {
    async fn accept(&self, conn: Connection) -> Result<(), AcceptError> {
        let remote_id = conn.remote_id().to_string();

        let (mut send, mut recv) = conn
            .accept_bi()
            .await
            .map_err(|e| io::Error::other(format!("accept_bi failed: {e}")))?;

        let payload = recv
            .read_to_end(MAX_PAYLOAD_BYTES)
            .await
            .map_err(|e| io::Error::other(format!("read failed: {e}")))?;

        match serde_json::from_slice::<ContentAnnouncement>(&payload) {
            Ok(announcement) => {
                match holds_space_grant(
                    &self.ticket_store,
                    &self.our_node_id,
                    &announcement.space_id,
                )
                .await
                {
                    Ok(true) => {
                        debug!(
                            remote = %remote_id,
                            space = %announcement.space_id,
                            hashes = announcement.content_hashes.len(),
                            "received content announcement"
                        );

                        self.content_providers
                            .register_batch(
                                &announcement.space_id,
                                &announcement.content_hashes,
                                &remote_id,
                            )
                            .await;
                    }
                    Ok(false) => {
                        debug!(
                            remote = %remote_id,
                            space = %announcement.space_id,
                            "ignoring content announcement for a space this node holds no grant in"
                        );
                    }
                    Err(e) => {
                        warn!(
                            remote = %remote_id,
                            space = %announcement.space_id,
                            error = %e,
                            "dropping content announcement: trust state unavailable"
                        );
                    }
                }
            }
            Err(e) => {
                warn!(
                    remote = %remote_id,
                    error = %e,
                    "malformed content announcement"
                );
            }
        }

        // Close the reply stream cleanly so the sender can wait on it as a
        // "announcement processed" checkpoint rather than racing the QUIC
        // connection-close path.
        let _ = send.finish();
        Ok(())
    }
}

// ── Sender (outbound) ────────────────────────────────────────────────────────

/// Announce content availability to a single peer.
///
/// Connects to the peer on [`CONTENT_ANNOUNCE_ALPN`] and sends a
/// [`ContentAnnouncement`].  Fire-and-forget — errors are logged but not
/// propagated.
pub async fn announce_content_to_peer(
    endpoint: &Endpoint,
    peer_addr: EndpointAddr,
    announcement: &ContentAnnouncement,
) -> Result<()> {
    let conn = endpoint
        .connect(peer_addr, CONTENT_ANNOUNCE_ALPN)
        .await
        .context("connect content-announce")?;

    let (mut send, mut recv) = conn.open_bi().await.context("open_bi")?;

    let bytes = serde_json::to_vec(announcement).context("serialize announcement")?;
    send.write_all(&bytes).await.context("write announcement")?;
    send.finish().context("finish send")?;

    // Wait for the receiver's reply-stream FIN before tearing down the
    // connection. The handler doesn't reply, so the read returns Ok(0) once
    // the server has finished accepting our payload — this gives us a deterministic
    // checkpoint that the announcement was processed instead of racing against
    // the connection-close path.
    let _ = recv.read_to_end(0).await;

    Ok(())
}

// ── Space membership ────────────────────────────────────────────────────────

/// Whether `node_id` holds a trust grant for exactly `space_id`, as granter or
/// as grantee.
///
/// Both directions count: we granted a peer something in the Space, or a peer
/// granted us something in it. A wildcard grant does not count — an
/// announcement names one Space, so the node must know that Space specifically.
pub async fn holds_space_grant(
    ticket_store: &SqliteTicketStore,
    node_id: &str,
    space_id: &str,
) -> Result<bool> {
    let outgoing = ticket_store.list_trust_grants_from(node_id).await?;
    if outgoing
        .iter()
        .any(|(_, trust_state)| trust_state.has_space_grant(space_id))
    {
        return Ok(true);
    }
    let incoming = ticket_store.list_trust_grants_to(node_id).await?;
    Ok(incoming
        .iter()
        .any(|(_, trust_state)| trust_state.has_space_grant(space_id)))
}

/// Compute the list of peer node IDs eligible to receive a content announcement
/// for the given space.
///
/// A peer is eligible only when `our_node_id` has issued it a grant that names
/// `space_id` and carries `can_announce_to`
/// ([`crate::domain::trust_reducer::TrustState::can_announce_to_space`]).
/// A wildcard grant never widens the announce set: it is not membership in any
/// Space.
///
/// Pure trust-cache query, no network. Exposed primarily for testing the
/// announcement-scoping invariant from [Story 18]; production callers should
/// prefer [`announce_content_to_peers`].
pub async fn eligible_announce_targets(
    state: &crate::AppState,
    space_id: &str,
) -> Result<Vec<String>> {
    let grants = state
        .ticket_store
        .list_trust_grants_from(&state.our_node_id)
        .await?;
    let mut targets = Vec::new();
    for (peer_id, trust_state) in grants {
        if trust_state.can_announce_to_space(space_id) {
            targets.push(peer_id);
        }
    }
    Ok(targets)
}

/// Announce content availability to all peers that have been granted
/// `can_announce_to` for the given space.
///
/// Trust direction: we (as granter) check our *outgoing* grants.
/// Each eligible peer receives the announcement in a spawned task.
pub async fn announce_content_to_peers(
    state: &crate::AppState,
    space_id: &str,
    content_hashes: Vec<String>,
) {
    if content_hashes.is_empty() {
        return;
    }

    let targets = match eligible_announce_targets(state, space_id).await {
        Ok(t) => t,
        Err(e) => {
            warn!(error = %e, "failed to list trust grants for content announcement");
            return;
        }
    };

    let announcement = ContentAnnouncement {
        space_id: space_id.to_string(),
        content_hashes,
    };

    for peer_id in targets {
        let Ok(node_id) = peer_id.parse::<iroh::EndpointId>() else {
            warn!(peer = %peer_id, "invalid EndpointId in trust grant — skipping announcement");
            continue;
        };

        let addr = EndpointAddr::from(node_id);
        let endpoint = state.endpoint.clone();
        let peer_id_owned = peer_id.clone();
        let ann = ContentAnnouncement {
            space_id: announcement.space_id.clone(),
            content_hashes: announcement.content_hashes.clone(),
        };

        tokio::spawn(async move {
            if let Err(e) = announce_content_to_peer(&endpoint, addr, &ann).await {
                debug!(
                    peer = %peer_id_owned,
                    error = %e,
                    "content announcement failed (fire-and-forget)"
                );
            }
        });
    }
}
