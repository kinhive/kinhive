//! Blob-level authorization via iroh-blobs EventSender interception.
//!
//! When a peer requests a blob, we verify that the peer has an active grant
//! for at least one share that references the requested hash.
//!
//! ## Architecture
//!
//! We create an [`EventSender`] with [`RequestMode::Intercept`] for get
//! requests. The provider fires a `GetRequestReceived` event before serving
//! each blob, and we respond with `Ok(())` (allow) or
//! `Err(AbortReason::Permission)` (reject).
//!
//! A [`BlobShareIndex`] maps blob hashes → set of share IDs that reference
//! them. It is populated during sync when doc entries are discovered.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use iroh::EndpointId;
use iroh_blobs::Hash;
use iroh_blobs::provider::events::{
    AbortReason, ConnectMode, EventMask, EventSender, ObserveMode, ProviderMessage, RequestMode,
};
use tokio::sync::RwLock;
use tracing::{debug, warn};

use crate::ticket_store::SqliteTicketStore;

// ── BlobShareIndex ───────────────────────────────────────────────────────────

/// Maps blob hashes to the set of share IDs that reference them.
///
/// Populated during sync when document entries are discovered.
#[derive(Debug, Default, Clone)]
pub struct BlobShareIndex {
    inner: Arc<RwLock<HashMap<Hash, HashSet<String>>>>,
}

impl BlobShareIndex {
    pub fn new() -> Self {
        Self::default()
    }

    /// Register that `hash` appears in `share_id`.
    pub async fn register(&self, hash: Hash, share_id: &str) {
        let mut map = self.inner.write().await;
        map.entry(hash).or_default().insert(share_id.to_string());
    }

    /// Register multiple hashes for a share.
    pub async fn register_batch(&self, hashes: &[Hash], share_id: &str) {
        let mut map = self.inner.write().await;
        for hash in hashes {
            map.entry(*hash).or_default().insert(share_id.to_string());
        }
    }

    /// Get the set of share IDs that reference a given hash.
    pub async fn shares_for_hash(&self, hash: &Hash) -> HashSet<String> {
        let map = self.inner.read().await;
        map.get(hash).cloned().unwrap_or_default()
    }

    /// Remove all entries associated with a share (called on share removal).
    pub async fn deregister_share(&self, share_id: &str) {
        let mut map = self.inner.write().await;
        map.retain(|_hash, shares| {
            shares.remove(share_id);
            !shares.is_empty()
        });
    }
}

// ── Connection tracking ──────────────────────────────────────────────────────

/// Maps connection IDs to the peer's endpoint ID (NodeId).
#[derive(Debug, Default)]
struct ConnectionMap {
    inner: HashMap<u64, EndpointId>,
}

// ── Blob auth handler ────────────────────────────────────────────────────────

/// Create an [`EventSender`] that intercepts blob requests for authorization.
///
/// Returns the sender (to pass to [`BlobsProtocol::new`]) and a
/// [`tokio::task::JoinHandle`] for the background authorization task.
pub fn create_blob_auth_sender(
    blob_share_index: BlobShareIndex,
    ticket_store: Arc<SqliteTicketStore>,
) -> (EventSender, tokio::task::JoinHandle<()>) {
    let mask = EventMask {
        connected: ConnectMode::Intercept,
        get: RequestMode::Intercept,
        get_many: RequestMode::Intercept,
        push: RequestMode::Disabled,
        observe: ObserveMode::None,
        throttle: Default::default(),
    };

    let (sender, rx) = EventSender::channel(64, mask);
    let handle = tokio::task::spawn(blob_auth_loop(rx, blob_share_index, ticket_store));
    (sender, handle)
}

async fn blob_auth_loop(
    mut rx: tokio::sync::mpsc::Receiver<ProviderMessage>,
    index: BlobShareIndex,
    ticket_store: Arc<SqliteTicketStore>,
) {
    let mut connections = ConnectionMap::default();

    while let Some(msg) = rx.recv().await {
        match msg {
            ProviderMessage::ClientConnected(msg) => {
                if let Some(eid) = msg.inner.endpoint_id {
                    connections.inner.insert(msg.inner.connection_id, eid);
                }
                // Always accept connection (AuthHook already validates at
                // connection level).
                msg.tx.send(Ok(())).await.ok();
            }
            ProviderMessage::ClientConnectedNotify(msg) => {
                if let Some(eid) = msg.inner.endpoint_id {
                    connections.inner.insert(msg.inner.connection_id, eid);
                }
            }
            ProviderMessage::ConnectionClosed(msg) => {
                connections.inner.remove(&msg.inner.connection_id);
            }
            ProviderMessage::GetRequestReceived(msg) => {
                let hash = msg.inner.request.hash;
                let connection_id = msg.inner.connection_id;
                let allowed =
                    check_blob_access(&connections, connection_id, &hash, &index, &ticket_store)
                        .await;
                if allowed {
                    msg.tx.send(Ok(())).await.ok();
                } else {
                    warn!(
                        connection_id,
                        hash = %hash,
                        "blob request denied: peer has no grant for any share referencing this hash"
                    );
                    msg.tx.send(Err(AbortReason::Permission)).await.ok();
                }
            }
            ProviderMessage::GetRequestReceivedNotify(_) => {
                // Notify-only variant, nothing to do.
            }
            ProviderMessage::GetManyRequestReceived(msg) => {
                // For get_many, check all hashes. If any is unauthorized, reject the
                // entire request.
                let connection_id = msg.inner.connection_id;
                let mut all_allowed = true;
                for hash in &msg.inner.request.hashes {
                    if !check_blob_access(&connections, connection_id, hash, &index, &ticket_store)
                        .await
                    {
                        warn!(
                            connection_id,
                            hash = %hash,
                            "get_many blob request denied: unauthorized hash"
                        );
                        all_allowed = false;
                        break;
                    }
                }
                if all_allowed {
                    msg.tx.send(Ok(())).await.ok();
                } else {
                    msg.tx.send(Err(AbortReason::Permission)).await.ok();
                }
            }
            ProviderMessage::GetManyRequestReceivedNotify(_) => {}
            ProviderMessage::PushRequestReceived(msg) => {
                // Push is disabled by mask, but reject if somehow received.
                msg.tx.send(Err(AbortReason::Permission)).await.ok();
            }
            ProviderMessage::PushRequestReceivedNotify(_) => {}
            ProviderMessage::ObserveRequestReceived(msg) => {
                msg.tx.send(Ok(())).await.ok();
            }
            ProviderMessage::ObserveRequestReceivedNotify(_) => {}
            ProviderMessage::Throttle(msg) => {
                msg.tx.send(Ok(())).await.ok();
            }
        }
    }
    debug!("blob auth loop exited — event channel closed");
}

/// Check whether the peer on `connection_id` should be allowed to fetch `hash`.
///
/// Returns `true` if:
/// - The hash is not tracked (unknown hash — might be internal/metadata, allow
///   to avoid breaking legitimate flows), OR
/// - The peer has an active grant for at least one share referencing this hash.
async fn check_blob_access(
    connections: &ConnectionMap,
    connection_id: u64,
    hash: &Hash,
    index: &BlobShareIndex,
    ticket_store: &SqliteTicketStore,
) -> bool {
    // Look up which shares reference this hash.
    let shares = index.shares_for_hash(hash).await;
    if shares.is_empty() {
        // Hash not in any tracked share — might be internal/metadata blob.
        // Allow to avoid breaking legitimate protocol flows.
        return true;
    }

    // Look up the peer's node ID from the connection map.
    let Some(endpoint_id) = connections.inner.get(&connection_id) else {
        // Unknown connection — shouldn't happen, but deny.
        warn!(connection_id, "blob auth: unknown connection_id");
        return false;
    };
    let node_id_str = endpoint_id.to_string();

    // Check if the peer has a grant for any share that references this hash.
    let peer_grants = match ticket_store
        .projected_peer_grants_for_node(&node_id_str)
        .await
    {
        Ok(grants) => grants,
        Err(e) => {
            warn!(error = %e, "failed to query peer grants for blob auth");
            // Fail open to avoid breaking sync for legitimate peers.
            return true;
        }
    };
    for share_id in &shares {
        if peer_grants.iter().any(|g| g.share_id == *share_id) {
            return true;
        }
    }

    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn blob_share_index_tracks_hashes() {
        let index = BlobShareIndex::new();
        let hash = Hash::from([1u8; 32]);

        assert!(index.shares_for_hash(&hash).await.is_empty());

        index.register(hash, "share-a").await;
        let shares = index.shares_for_hash(&hash).await;
        assert_eq!(shares.len(), 1);
        assert!(shares.contains("share-a"));

        index.register(hash, "share-b").await;
        let shares = index.shares_for_hash(&hash).await;
        assert_eq!(shares.len(), 2);
    }

    #[tokio::test]
    async fn blob_share_index_batch_register() {
        let index = BlobShareIndex::new();
        let hashes = vec![Hash::from([1u8; 32]), Hash::from([2u8; 32])];

        index.register_batch(&hashes, "share-x").await;
        assert!(index.shares_for_hash(&hashes[0]).await.contains("share-x"));
        assert!(index.shares_for_hash(&hashes[1]).await.contains("share-x"));
    }

    #[tokio::test]
    async fn deregister_share_removes_entries() {
        let index = BlobShareIndex::new();
        let hash_a = Hash::from([1u8; 32]);
        let hash_b = Hash::from([2u8; 32]);

        index.register(hash_a, "share-a").await;
        index.register(hash_a, "share-b").await;
        index.register(hash_b, "share-a").await;

        // Deregister share-a: hash_a should still have share-b, hash_b should be gone
        index.deregister_share("share-a").await;

        let shares_a = index.shares_for_hash(&hash_a).await;
        assert_eq!(shares_a.len(), 1);
        assert!(shares_a.contains("share-b"));

        // hash_b was only in share-a, should be completely removed
        assert!(index.shares_for_hash(&hash_b).await.is_empty());
    }
}
