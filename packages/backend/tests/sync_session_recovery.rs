//! Regression: a joined space recovers from a sync round that never completes.
//!
//! The iroh-docs live engine keeps one in-memory session state per
//! `(namespace, peer)` pair. A round that ends without a finished exchange — a
//! dial the peer refuses as already syncing, or a connection that goes quiet —
//! leaves the pair marked as running, and every later `start_sync` for it is
//! dropped locally, so the space never syncs again until the process restarts
//! (iroh-docs#121, fix iroh-docs#111; the refuse path surfaces as a close
//! error, iroh-docs#122). The supervisor must rebuild the session instead of
//! re-dialing into a dropped request forever.
//!
//! The peer is a real iroh endpoint that holds the first connection open
//! without answering and serves a real docs replica afterwards, so the test
//! observes both halves: the request reaches the peer again, and its entry
//! replicates.

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use common::support::{TestNode, wait_until};
use iroh::protocol::{AcceptError, ProtocolHandler};
use iroh::{Endpoint, RelayMode};

/// A docs peer that leaves the first sync request unanswered and then serves a
/// real replica.
struct StallingPeer {
    requests: Arc<AtomicUsize>,
    docs: Arc<iroh_docs::protocol::Docs>,
    /// The unanswered connection stays open: nothing in the engine times a
    /// request out, so the dialer waits until its process ends.
    held: tokio::sync::Mutex<Vec<iroh::endpoint::Connection>>,
}

impl std::fmt::Debug for StallingPeer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StallingPeer")
            .field("requests", &self.requests.load(Ordering::SeqCst))
            .finish_non_exhaustive()
    }
}

impl ProtocolHandler for StallingPeer {
    async fn accept(&self, connection: iroh::endpoint::Connection) -> Result<(), AcceptError> {
        if self.requests.fetch_add(1, Ordering::SeqCst) == 0 {
            self.held.lock().await.push(connection.clone());
            let _ = connection.closed().await;
            return Ok(());
        }
        self.docs.accept(connection).await
    }
}

/// The endpoint's dialable loopback address.
fn loopback_addr(endpoint: &Endpoint) -> iroh::EndpointAddr {
    let mut addr = iroh::EndpointAddr::new(endpoint.id());
    for socket in endpoint.bound_sockets() {
        let ip = match socket.ip() {
            std::net::IpAddr::V4(ip) if ip.is_unspecified() => {
                std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST)
            }
            std::net::IpAddr::V6(ip) if ip.is_unspecified() => {
                std::net::IpAddr::V6(std::net::Ipv6Addr::LOCALHOST)
            }
            ip => ip,
        };
        addr = addr.with_ip_addr(std::net::SocketAddr::new(ip, socket.port()));
    }
    addr
}

/// Spec: specs/sync-reconciliation.md § "Watcher Restoration on Startup"
#[tokio::test(flavor = "multi_thread")]
async fn stalled_sync_round_does_not_wedge_a_joined_space() -> anyhow::Result<()> {
    let node = TestNode::start().await?;
    let doc = node.state.docs.create().await?;
    let ticket = doc
        .share(
            iroh_docs::api::protocol::ShareMode::Write,
            iroh_docs::api::protocol::AddrInfoOptions::Id,
        )
        .await?;

    // The peer's replica holds one entry that the node does not have.
    let peer_endpoint = Endpoint::builder(iroh::endpoint::presets::N0)
        .relay_mode(RelayMode::Disabled)
        .bind()
        .await?;
    let peer_dir = tempfile::tempdir()?;
    let peer_blobs_dir = peer_dir.path().join("blobs");
    std::fs::create_dir_all(&peer_blobs_dir)?;
    let peer_blobs = iroh_blobs::store::fs::FsStore::load_with_opts(
        peer_blobs_dir.join("blobs.db"),
        iroh_blobs::store::fs::options::Options::new(&peer_blobs_dir),
    )
    .await?;
    let peer_gossip = iroh_gossip::net::Gossip::builder().spawn(peer_endpoint.clone());
    let peer_docs = iroh_docs::protocol::Docs::memory()
        .spawn(peer_endpoint.clone(), peer_blobs.into(), peer_gossip)
        .await?;
    let peer_replica = peer_docs
        .api()
        .import_namespace(ticket.capability.clone())
        .await?;
    let peer_author = peer_docs.api().author_create().await?;
    peer_replica
        .set_bytes(
            peer_author,
            "file:from-peer.txt",
            bytes::Bytes::from_static(b"from-peer"),
        )
        .await?;
    peer_replica.start_sync(Vec::new()).await?;

    let requests = Arc::new(AtomicUsize::new(0));
    let peer = Arc::new(StallingPeer {
        requests: requests.clone(),
        docs: Arc::new(peer_docs),
        held: tokio::sync::Mutex::new(Vec::new()),
    });
    let peer_addr = loopback_addr(&peer_endpoint);
    node.state.auth.allow(peer_endpoint.id());
    let _router = iroh::protocol::Router::builder(peer_endpoint.clone())
        .accept(iroh_docs::ALPN, peer.clone())
        .spawn();

    // Join: the first round never answers, leaving the pair marked as running.
    doc.start_sync(vec![peer_addr.clone()]).await?;
    wait_until(Duration::from_secs(20), Duration::from_millis(200), || {
        let requests = requests.clone();
        async move { Ok(requests.load(Ordering::SeqCst) >= 1) }
    })
    .await?;

    // The supervisor owns the session from here: it must notice that the
    // round never completed and rebuild the session.
    kinhive_backend::handlers::join_pipeline::spawn_sync_supervisor(doc.clone(), vec![peer_addr]);

    wait_until(Duration::from_secs(45), Duration::from_millis(500), || {
        let requests = requests.clone();
        async move { Ok(requests.load(Ordering::SeqCst) >= 2) }
    })
    .await
    .map_err(|_| {
        anyhow::anyhow!(
            "the stalled round wedged the space: the peer was asked {} time(s) and never again",
            requests.load(Ordering::SeqCst)
        )
    })?;

    wait_until(Duration::from_secs(45), Duration::from_millis(500), || {
        let doc = doc.clone();
        async move {
            let key =
                iroh_docs::store::Query::single_latest_per_key().key_exact("file:from-peer.txt");
            Ok(doc.get_one(key).await?.is_some())
        }
    })
    .await
    .map_err(|_| anyhow::anyhow!("the rebuilt session replicated no entry from the peer"))?;

    Ok(())
}
