//! In-process multi-peer test harness for download/announce flows (Story 55).
//!
//! `TestDownloadCluster` stands up N `TestNode`-shaped backends on loopback
//! Iroh endpoints, mutually exchanges their addressing info via in-memory
//! address lookup, and drives the actual download / announce code paths
//! end-to-end without mocks.
//!
//! Spec: specs/sync-reconciliation.md § "Multi-Source Download"

#![allow(dead_code)]

use std::sync::Arc;
use std::sync::atomic::AtomicU64;

use anyhow::{Context, Result, anyhow};
use bytes::Bytes;
use iroh::address_lookup::memory::MemoryLookup;
use iroh::endpoint_info::EndpointInfo;
use iroh::{Endpoint, EndpointAddr, RelayMode};
use iroh_blobs::Hash;
use iroh_blobs::api::Store as BlobsStore;
use iroh_blobs::store::fs::FsStore;
use tempfile::TempDir;
use tokio::sync::Mutex;
use tokio::sync::Notify;

use kinhive_backend::AppState;
use kinhive_backend::activity::ActivityStore;
use kinhive_backend::auth::AuthHook;
use kinhive_backend::blob_auth::BlobShareIndex;
use kinhive_backend::config::AppConfig;
use kinhive_backend::domain::event_emitter::{emit_strict, peer_event, trust_event};
use kinhive_backend::domain::peer_reducer::PeerEvent;
use kinhive_backend::domain::trust_reducer::{TrustCaps, TrustEvent};
use kinhive_backend::mirror_state::MirrorStateStore;
use kinhive_backend::store::content_provider_registry::{
    ContentProviderRegistry, DownloadStatsTracker,
};
use kinhive_backend::ticket_policy::TicketPolicyEngine;
use kinhive_backend::ticket_store::SqliteTicketStore;

/// One node in a [`TestDownloadCluster`]: real Iroh endpoint, real blob store,
/// real ticket store, and a shared `MemoryLookup` that the cluster uses to
/// connect peers without DNS / pkarr / relay.
pub struct ClusterNode {
    pub state: Arc<AppState>,
    pub address_lookup: MemoryLookup,
    _data_dir: TempDir,
    blob_auth_handle: tokio::task::JoinHandle<()>,
    /// Holding the iroh `Router` keeps spawned protocol handlers alive for
    /// the lifetime of the node. Drop = handlers torn down = connection refused.
    iroh_router: iroh::protocol::Router,
}

impl ClusterNode {
    pub fn node_id(&self) -> String {
        self.state.our_node_id.clone()
    }

    pub fn endpoint_addr(&self) -> EndpointAddr {
        self.state.endpoint.addr()
    }

    /// Stop the node and best-effort flush its background tasks.
    pub async fn close(self) {
        // Shutting down the iroh router gracefully closes all open ALPN
        // handlers, then closes the underlying endpoint.
        let _ = self.iroh_router.shutdown().await;
        self.blob_auth_handle.abort();
    }
}

/// In-process multi-peer cluster for exercising real Iroh blob transfer
/// between backends on loopback.
pub struct TestDownloadCluster {
    pub nodes: Vec<ClusterNode>,
}

impl TestDownloadCluster {
    /// Spin up `n` backends sharing a single in-memory address lookup so
    /// every node can dial every other node by `EndpointId` alone.
    pub async fn start(n: usize) -> Result<Self> {
        assert!(n >= 1, "TestDownloadCluster requires at least one node");
        let address_lookup = MemoryLookup::new();
        let mut nodes = Vec::with_capacity(n);
        for _ in 0..n {
            nodes.push(spawn_cluster_node(address_lookup.clone()).await?);
        }
        // Wait for every endpoint to bind real sockets so its EndpointAddr
        // contains direct addresses we can publish into the shared lookup.
        // `Endpoint::online()` waits for relay status, which we have disabled,
        // so poll `watch_addr()` until at least one IP transport appears.
        for node in &nodes {
            tokio::time::timeout(
                std::time::Duration::from_secs(5),
                wait_for_direct_addrs(&node.state.endpoint),
            )
            .await
            .context("endpoint never produced direct addresses")?;
        }
        // Publish each node's addressing info into the shared lookup so peers
        // can resolve EndpointId → EndpointAddr without DNS or relay.
        for node in &nodes {
            let info: EndpointInfo = node.endpoint_addr().into();
            address_lookup.add_endpoint_info(info);
            // Allow every other node through each AuthHook so the inter-node
            // QUIC handshake is not rejected.
            for other in &nodes {
                if other.state.our_node_id != node.state.our_node_id {
                    let other_id = other.state.endpoint.id();
                    node.state.auth.allow(other_id);
                }
            }
        }
        Ok(Self { nodes })
    }

    /// Convenience accessor.
    pub fn node(&self, idx: usize) -> &ClusterNode {
        &self.nodes[idx]
    }

    /// Issue an outgoing trust grant FROM `granter_idx` TO `grantee_idx`
    /// for `space_id` with the given capabilities.
    ///
    /// Trust is directional: the grant is recorded on **both** sides because
    /// the production trust_announce ALPN propagation is out of scope for
    /// these tests. Production code paths inspect:
    ///
    /// - granter's own outgoing grants (announce_content_to_peers)
    /// - the grantee's local view of the granter's grants (filter_trusted_providers)
    ///
    /// Both sides see the same event, keyed by `trust:{granter}:{grantee}`.
    pub async fn grant_trust(
        &self,
        granter_idx: usize,
        grantee_idx: usize,
        space_id: &str,
        caps: TrustCaps,
    ) -> Result<()> {
        let granter_id = self.nodes[granter_idx].state.our_node_id.clone();
        let grantee_id = self.nodes[grantee_idx].state.our_node_id.clone();
        let make_event = || {
            trust_event(
                format!("{granter_id}:{grantee_id}"),
                TrustEvent::SpaceTrustGranted {
                    granter_node_id: granter_id.clone(),
                    grantee_node_id: grantee_id.clone(),
                    space_id: space_id.to_string(),
                    capabilities: caps.clone(),
                },
            )
        };
        emit_strict(&self.nodes[granter_idx].state.ticket_store, &[make_event()])
            .await
            .context("emit trust grant on granter")?;
        if granter_idx != grantee_idx {
            emit_strict(&self.nodes[grantee_idx].state.ticket_store, &[make_event()])
                .await
                .context("emit trust grant on grantee")?;
        }
        Ok(())
    }

    /// Ingest `data` into `provider_idx`'s local blob store and register it
    /// in `consumer_idx`'s `ContentProviderRegistry` for `space_id`.
    /// Also wires the blob into the provider's `BlobShareIndex` and emits a
    /// `PeerEvent::GrantCreated` on the provider so the blob-auth gate
    /// allows the consumer to fetch it.
    ///
    /// Returns the blob hash.
    pub async fn ingest_blob_for(
        &self,
        provider_idx: usize,
        consumer_idx: usize,
        space_id: &str,
        data: Bytes,
    ) -> Result<Hash> {
        let provider = &self.nodes[provider_idx];
        let consumer = &self.nodes[consumer_idx];
        let provider_id = provider.state.our_node_id.clone();
        let consumer_id = consumer.state.our_node_id.clone();
        let tag = provider
            .state
            .blobs
            .add_bytes(data)
            .temp_tag()
            .await
            .context("add bytes")?;
        let hash = tag.hash();
        // Persist permanently (drop the temp tag with a permanent reference).
        provider
            .state
            .blobs
            .tags()
            .set(hash.to_string(), hash)
            .await
            .context("persist blob tag")?;
        provider
            .state
            .blob_share_index
            .register(hash, space_id)
            .await;
        // Grant the consumer access to this share so the blob-auth gate on the
        // provider answers "allow" on a get request from this peer.
        let grant_event = peer_event(
            consumer_id.clone(),
            PeerEvent::GrantCreated {
                node_id: consumer_id.clone(),
                share_id: space_id.to_string(),
                capability: "Read".to_string(),
                entitlement_id: None,
            },
        );
        emit_strict(&provider.state.ticket_store, &[grant_event])
            .await
            .context("emit peer grant for blob auth")?;
        consumer
            .state
            .content_providers
            .register(space_id, &hash.to_string(), &provider_id)
            .await;
        Ok(hash)
    }

    /// Return ordered ID list for assertion convenience.
    pub fn node_ids(&self) -> Vec<String> {
        self.nodes.iter().map(|n| n.node_id()).collect()
    }

    /// Shut down all nodes in the cluster.
    pub async fn close(self) {
        for node in self.nodes {
            node.close().await;
        }
    }
}

async fn spawn_cluster_node(address_lookup: MemoryLookup) -> Result<ClusterNode> {
    let data_dir = tempfile::tempdir()?;
    let path = data_dir.path();
    std::fs::create_dir_all(path.join("blobs"))?;
    std::fs::create_dir_all(path.join("docs"))?;

    let auth_hook = AuthHook::new();

    // Loopback only: relay disabled, address lookup via shared MemoryLookup.
    let endpoint = Endpoint::builder(iroh::endpoint::presets::Minimal)
        .relay_mode(RelayMode::Disabled)
        .address_lookup(address_lookup.clone())
        .hooks(auth_hook.clone())
        .bind()
        .await
        .context("bind endpoint")?;

    let fs_store = FsStore::load(path.join("blobs"))
        .await
        .context("blob store")?;
    let blobs_store: BlobsStore = fs_store.into();

    let gossip = iroh_gossip::net::Gossip::builder().spawn(endpoint.clone());
    let docs = iroh_docs::protocol::Docs::persistent(path.join("docs"))
        .spawn(endpoint.clone(), blobs_store.clone(), gossip.clone())
        .await
        .context("docs")?;
    let docs_api = Arc::new(docs.api().clone());

    let mirror_state = Arc::new(
        MirrorStateStore::load(path.join("mirror_state.sqlite3"))
            .await
            .context("mirror state")?,
    );
    let ticket_store = Arc::new(
        SqliteTicketStore::load(path.join("tickets.sqlite3"))
            .await
            .context("ticket store")?,
    );
    let policy_engine =
        Arc::new(TicketPolicyEngine::new().map_err(|e| anyhow!("policy engine: {e}"))?);
    auth_hook.set_grant_store(ticket_store.clone());

    let blob_share_index = BlobShareIndex::new();
    let watcher_manager = kinhive_backend::fs::WatcherManager::new(
        docs_api.clone(),
        mirror_state.clone(),
        blob_share_index.clone(),
    );
    let read_sync = Arc::new(kinhive_backend::sync::ReadSyncManager::new());

    let (blob_event_sender, blob_auth_handle) = kinhive_backend::blob_auth::create_blob_auth_sender(
        blob_share_index.clone(),
        ticket_store.clone(),
        kinhive_backend::blob_auth::InternalBlobAllowList::default(),
    );

    let content_providers = ContentProviderRegistry::new();

    // Build the iroh Router with the same ALPN handlers as production so that
    // blob transfer + content announcements resolve real handlers on the wire.
    // The router is held on `ClusterNode` to keep its spawned accept loops
    // alive for the lifetime of the node.
    let iroh_router = iroh::protocol::Router::builder(endpoint.clone())
        .accept(
            iroh_blobs::ALPN,
            Arc::new(iroh_blobs::BlobsProtocol::new(
                &blobs_store,
                Some(blob_event_sender),
            )),
        )
        .accept(iroh_gossip::ALPN, Arc::new(gossip.clone()))
        .accept(iroh_docs::ALPN, Arc::new(docs.clone()))
        .accept(
            kinhive_backend::protocol::content_announce::CONTENT_ANNOUNCE_ALPN,
            Arc::new(
                kinhive_backend::protocol::content_announce::ContentAnnounceHandler::new(
                    content_providers.clone(),
                    ticket_store.clone(),
                    endpoint.id().to_string(),
                ),
            ),
        )
        .spawn();

    let our_node_id = endpoint.id().to_string();

    let content_downloader = kinhive_backend::sync::multi_source_download::build_content_downloader(
        &blobs_store,
        &endpoint,
        &AppConfig::default(),
    );
    let state = Arc::new(AppState {
        config: AppConfig::default(),
        our_node_id,
        endpoint,
        docs: docs_api,
        blobs: blobs_store,
        watchers: watcher_manager,
        auth: auth_hook,
        mirror_state,
        read_sync,
        ticket_store,
        policy_engine,
        activity_store: Arc::new(Mutex::new(ActivityStore::new(64))),
        ticket_seq: Arc::new(AtomicU64::new(1)),
        content_providers,
        download_stats: DownloadStatsTracker::new(),
        content_downloader,
        blob_share_index,
        expiry_notify: Arc::new(Notify::new()),
        compaction_tracker: Arc::new(kinhive_backend::services::compaction::IdleTracker::new()),
    });

    Ok(ClusterNode {
        state,
        address_lookup,
        _data_dir: data_dir,
        blob_auth_handle,
        iroh_router,
    })
}

/// Poll the endpoint until it has at least one direct (IP) transport.
///
/// We disable relay mode for the cluster, so `Endpoint::online()` (which
/// waits for a relay handshake) will never resolve. The address watcher
/// emits an updated `EndpointAddr` as soon as the local UDP socket has been
/// bound and probed, which is everything peer-to-peer dials on loopback need.
async fn wait_for_direct_addrs(endpoint: &Endpoint) {
    use iroh::Watcher;
    let mut watcher = endpoint.watch_addr();
    loop {
        let addr = watcher.get();
        if addr.ip_addrs().next().is_some() {
            return;
        }
        if watcher.updated().await.is_err() {
            return;
        }
    }
}
