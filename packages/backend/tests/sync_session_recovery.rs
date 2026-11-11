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
//!
//! The second regression covers the opposite failure: a supervisor that never
//! learns the space has a live neighbor re-dials a healthy space forever. Its
//! liveness input is the engine's gossip `NeighborUp`, which is edge-triggered
//! and never replayed, so a supervisor that subscribes after its first dial
//! misses the join's own edge and treats a connected space as neighbourless.
//! That test counts connections at a second ticket peer that stays reachable
//! across the owner's death, so "no dials while healthy" and "a dial after the
//! owner leaves" are both observed on the wire.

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
    kinhive_backend::handlers::join_pipeline::spawn_sync_supervisor(
        doc.clone(),
        vec![peer_addr],
        node.state.auth.clone(),
    );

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

/// A docs peer that serves a real replica and counts the docs connections it
/// accepts, so a test observes dials on the wire instead of in the log.
struct CountingPeer {
    connections: Arc<AtomicUsize>,
    docs: Arc<iroh_docs::protocol::Docs>,
}

impl std::fmt::Debug for CountingPeer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CountingPeer")
            .field("connections", &self.connections.load(Ordering::SeqCst))
            .finish_non_exhaustive()
    }
}

impl ProtocolHandler for CountingPeer {
    async fn accept(&self, connection: iroh::endpoint::Connection) -> Result<(), AcceptError> {
        self.connections.fetch_add(1, Ordering::SeqCst);
        self.docs.accept(connection).await
    }
}

/// Spec: specs/sync-reconciliation.md § "Watcher Restoration on Startup"
#[tokio::test(flavor = "multi_thread")]
async fn healthy_joined_space_stops_redialing_and_redials_after_the_owner_leaves()
-> anyhow::Result<()> {
    // The owner: a real node whose replica the joiner imports. It is shut down
    // mid-test, so the space loses the only ticket peer that serves content.
    let owner = TestNode::start().await?;
    let owner_root = tempfile::tempdir()?;
    let share = common::share_ticket_flow::create_share(
        &owner,
        "e2e-redial-liveness",
        Some(owner_root.path().to_str().unwrap()),
    )
    .await?;
    let share_id = share["id"].as_str().unwrap().to_owned();
    tokio::fs::write(owner_root.path().join("seed.txt"), b"seed").await?;
    tokio::time::sleep(Duration::from_secs(3)).await;

    // Ticket issuance registers the owner's replica for live sync
    // (`doc.share()`); without it the owner refuses the joiner's dial.
    let namespace_id = share_id.parse::<iroh_docs::NamespaceId>()?;
    let owner_doc = owner
        .state
        .docs
        .open(namespace_id)
        .await?
        .ok_or_else(|| anyhow::anyhow!("owner doc not found"))?;
    owner_doc
        .share(
            iroh_docs::api::protocol::ShareMode::Read,
            iroh_docs::api::protocol::AddrInfoOptions::Id,
        )
        .await?;

    // A second docs peer that stays up for the whole test and never joins the
    // space's gossip topic, so it is reachable but never a live neighbor. The
    // supervisor dials it only when it believes the space has no live neighbor,
    // which makes its connection count the re-dial signal.
    let probe_endpoint = Endpoint::builder(iroh::endpoint::presets::N0)
        .relay_mode(RelayMode::Disabled)
        .bind()
        .await?;
    let probe_dir = tempfile::tempdir()?;
    let probe_blobs_dir = probe_dir.path().join("blobs");
    std::fs::create_dir_all(&probe_blobs_dir)?;
    let probe_blobs = iroh_blobs::store::fs::FsStore::load_with_opts(
        probe_blobs_dir.join("blobs.db"),
        iroh_blobs::store::fs::options::Options::new(&probe_blobs_dir),
    )
    .await?;
    let probe_gossip = iroh_gossip::net::Gossip::builder().spawn(probe_endpoint.clone());
    let probe_docs = iroh_docs::protocol::Docs::memory()
        .spawn(probe_endpoint.clone(), probe_blobs.into(), probe_gossip)
        .await?;
    let connections = Arc::new(AtomicUsize::new(0));
    let probe = Arc::new(CountingPeer {
        connections: connections.clone(),
        docs: Arc::new(probe_docs),
    });
    let _probe_router = iroh::protocol::Router::builder(probe_endpoint.clone())
        .accept(iroh_docs::ALPN, probe.clone())
        .spawn();

    // Join the space the way the pipeline does, but without a supervisor yet:
    // import the replica, apply the joined-space policy and start live sync.
    let ticket = iroh_docs::DocTicket::new(
        iroh_docs::Capability::Read(namespace_id),
        vec![
            loopback_addr(&owner.state.endpoint),
            loopback_addr(&probe_endpoint),
        ],
    );
    let node = TestNode::start().await?;
    common::peer_auth::cross_whitelist(&owner, &node);
    let doc = node
        .state
        .docs
        .import_namespace(ticket.capability.clone())
        .await?;
    doc.set_download_policy(kinhive_backend::handlers::join_pipeline::joined_space_policy())
        .await?;
    doc.start_sync(ticket.nodes.clone()).await?;

    // The space really is connected: the owner's entry replicates, and the
    // engine holds a live gossip connection to the owner.
    wait_until(Duration::from_secs(60), Duration::from_millis(200), || {
        let doc = doc.clone();
        async move {
            let key = iroh_docs::store::Query::single_latest_per_key().key_exact("file:seed.txt");
            Ok(doc.get_one(key).await?.is_some())
        }
    })
    .await
    .map_err(|_| anyhow::anyhow!("the joined replica never replicated the owner's entry"))?;
    let owner_id = owner.state.endpoint.id();
    wait_until(Duration::from_secs(30), Duration::from_millis(200), || {
        let auth = node.state.auth.clone();
        async move {
            Ok(auth
                .live_connections(&owner_id)
                .iter()
                .any(|conn| conn.alpn() == iroh_gossip::ALPN))
        }
    })
    .await
    .map_err(|_| anyhow::anyhow!("the space never established a gossip connection to the owner"))?;

    // Attach the supervisor only now, after the join's own `NeighborUp` edge
    // has already been emitted. That is the ordering a live host hits when the
    // engine connects before the supervisor subscribes, and the edge is never
    // replayed, so a supervisor that trusts neighbour events alone believes the
    // space is neighbourless for its whole life.
    tokio::time::sleep(Duration::from_secs(2)).await;
    let peers = vec![
        loopback_addr(&owner.state.endpoint),
        loopback_addr(&probe_endpoint),
    ];
    kinhive_backend::handlers::join_pipeline::spawn_sync_supervisor(
        doc.clone(),
        peers,
        node.state.auth.clone(),
    );

    // Healthy: the supervisor dials the ticket's peers once, then observes the
    // live gossip connection and stops. A supervisor that re-dials a healthy
    // space keeps opening docs connections to the probe.
    wait_until(Duration::from_secs(30), Duration::from_millis(200), || {
        let connections = connections.clone();
        async move { Ok(connections.load(Ordering::SeqCst) >= 1) }
    })
    .await
    .map_err(|_| anyhow::anyhow!("the supervisor never dialed the ticket's peers"))?;
    tokio::time::sleep(Duration::from_secs(10)).await;
    let settled = connections.load(Ordering::SeqCst);
    tokio::time::sleep(Duration::from_secs(25)).await;
    let after_idle = connections.load(Ordering::SeqCst);
    assert_eq!(
        after_idle, settled,
        "a healthy joined space must stop re-dialing its ticket peers: the probe accepted \
         {settled} connection(s) when the space settled and {after_idle} after 25 s of idle"
    );

    // Disconnect: the owner leaves for good, so the space loses its gossip
    // neighbour and the supervisor must dial the remaining ticket peer again.
    let owner_dir = owner.close_returning_dir().await;
    wait_until(Duration::from_secs(120), Duration::from_millis(500), || {
        let connections = connections.clone();
        async move { Ok(connections.load(Ordering::SeqCst) > after_idle) }
    })
    .await
    .map_err(|_| {
        anyhow::anyhow!(
            "a disconnected space never re-dialed its remaining ticket peer; the probe still \
             counts {} connection(s)",
            connections.load(Ordering::SeqCst)
        )
    })?;

    drop(owner_dir);
    node.close().await;
    Ok(())
}
