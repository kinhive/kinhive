//! Shared application state and the handles returned from app construction.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64};

use iroh::Endpoint;
use iroh::protocol::Router as IrohRouter;
use iroh_blobs::api::Store as BlobsStore;
use iroh_docs::api::DocsApi;

use crate::activity::{ActivityEvent, ActivityEventKind, ActivityStore, build_activity_event};
use crate::auth::AuthHook;
use crate::blob_auth;
use crate::config::AppConfig;
use crate::fs::WatcherManager;
use crate::mirror_state::MirrorStateStore;
use crate::services::compaction::IdleTracker;
use crate::store::content_provider_registry::{ContentProviderRegistry, DownloadStatsTracker};
use crate::store::ticket_store::SqliteTicketStore;
use crate::sync::ReadSyncManager;
use crate::ticket_policy::TicketPolicyEngine;

#[derive(Clone)]
pub struct AppState {
    pub config: AppConfig,
    pub endpoint: Endpoint,
    pub our_node_id: String,
    pub docs: Arc<DocsApi>,
    pub blobs: BlobsStore,
    pub watchers: WatcherManager,
    pub auth: AuthHook,
    pub mirror_state: Arc<MirrorStateStore>,
    pub read_sync: Arc<ReadSyncManager>,
    pub ticket_store: Arc<SqliteTicketStore>,
    pub policy_engine: Arc<TicketPolicyEngine>,
    pub activity_store: Arc<tokio::sync::Mutex<ActivityStore>>,
    /// Client error reports, read only by the diagnostics bundle.
    pub diagnostics_client_events: crate::store::diagnostics::DiagnosticsClientEvents,
    pub ticket_seq: Arc<AtomicU64>,
    pub content_providers: ContentProviderRegistry,
    pub download_stats: DownloadStatsTracker,
    pub content_fetcher: crate::sync::multi_source_download::ContentFetcher,
    pub blob_share_index: blob_auth::BlobShareIndex,
    /// Root of this node's on-disk state: the blob store, the doc store and the
    /// SQLite files. The disk preflight measures the store's copy of a cycle's
    /// plan against the free space here.
    pub data_dir: PathBuf,
    /// Consecutive-failure bookkeeping that parks a provider which keeps
    /// failing, so an unreachable peer stops being redialled every cycle.
    pub retry_ledger: crate::sync::retry_ledger::PeerRetryLedger,
    /// `(provider, hash)` pairs a provider answered "I do not have this blob"
    /// for. Separate from the retry ledger, which means "peer unreachable".
    pub blob_demotions: crate::sync::blob_demotion::BlobDemotionSet,
    /// Notifies the enforcement task when a new entitlement with an expiry is created.
    pub expiry_notify: Arc<tokio::sync::Notify>,
    /// Idle-detection state for the event-stream compaction loop.
    pub compaction_tracker: Arc<IdleTracker>,
    /// Blob reclamation bookkeeping: the collector's protect callback and the
    /// stall surface that reports a stopped collector.
    pub blob_reclaim: Arc<crate::services::blob_reclaim::BlobReclaim>,
    /// The deny inputs the Space control plane verifies against.
    pub deny_snapshot: Arc<crate::store::deny_snapshot::DenySnapshot>,
    /// Per-grant issue locks, shared by the claim path and the control plane.
    pub grant_locks: crate::services::window_service::GrantLocks,
    /// Whether this node holds any Space's signing material, so the control
    /// plane serves `WindowRenew`.
    pub space_issuing: Arc<AtomicBool>,
    /// The byte-plane shadow: the target rule observed beside the gate.
    pub space_shadow: crate::space_shadow::SpaceShadow,
    /// Owned v2 Spaces: manifest log, key service and holder state.
    pub space_v2: Arc<crate::services::space_v2::SpaceV2Service>,
}

/// Handles returned from [`crate::create_app`] for graceful shutdown in the caller.
pub struct ServerHandles {
    pub endpoint: Endpoint,
    pub watchers: WatcherManager,
    pub read_sync: Arc<ReadSyncManager>,
    pub(crate) iroh_router: IrohRouter,
    pub(crate) auth_enforce_handle: tokio::task::JoinHandle<()>,
    pub(crate) blob_auth_handle: tokio::task::JoinHandle<()>,
    pub(crate) compaction_handle: tokio::task::JoinHandle<()>,
    pub(crate) invite_retention_handle: tokio::task::JoinHandle<()>,
    pub(crate) blob_reclaim_stall_handle: tokio::task::JoinHandle<()>,
    pub(crate) window_renewal_handle: tokio::task::JoinHandle<()>,
    pub(crate) space_shadow_handle: tokio::task::JoinHandle<()>,
    pub(crate) v2_sync_handle: tokio::task::JoinHandle<()>,
    pub(crate) v2_rotation_handle: Option<tokio::task::JoinHandle<()>>,
}

impl AppState {
    pub async fn record_activity(
        &self,
        kind: ActivityEventKind,
        message: String,
        share_id: Option<String>,
        peer_id: Option<String>,
        ticket_id: Option<String>,
    ) {
        let mut store = self.activity_store.lock().await;
        store.push(build_activity_event(
            kind, message, share_id, peer_id, ticket_id,
        ));
    }

    pub async fn activity_events(&self) -> Vec<ActivityEvent> {
        let store = self.activity_store.lock().await;
        store.list()
    }
}

impl ServerHandles {
    pub async fn close(self) {
        self.auth_enforce_handle.abort();
        self.blob_auth_handle.abort();
        self.compaction_handle.abort();
        self.invite_retention_handle.abort();
        self.blob_reclaim_stall_handle.abort();
        self.window_renewal_handle.abort();
        self.space_shadow_handle.abort();
        self.v2_sync_handle.abort();
        if let Some(handle) = self.v2_rotation_handle {
            handle.abort();
        }
        self.read_sync.stop_all().await;
        self.watchers.stop_all().await;
        let _ = self.iroh_router.shutdown().await;
        self.endpoint.close().await;
    }
}
