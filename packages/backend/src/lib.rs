#![warn(clippy::print_stdout, clippy::print_stderr)]

pub mod admin_token;
pub mod api_types;
pub mod auth;
pub mod blob_auth;
pub mod config;
pub mod doc_keys;
pub mod domain;
pub mod error;
pub mod fs;
pub mod handlers;
pub mod protocol;
pub mod reconciler;
pub mod services;
pub mod store;
pub mod sync;

// Public API re-exports: convenience aliases for common submodules.
pub use store::activity;
pub use store::entitlement_store;
pub use store::event_store;
pub use store::mirror_state;
pub use store::peer_grant_store;
pub use store::projection_cache;
pub use store::ticket_store;

use protocol::content_announce;
pub use protocol::entitlement_claim;
use protocol::trust_announce;

pub use domain::event_emitter;
pub use domain::events;
pub use domain::peer_reducer;
pub use domain::reducer;
pub use domain::space_invite;
pub use domain::sync_reducer;
pub use domain::ticket_policy;
pub use domain::ticket_reducer;
pub use domain::trust_reducer;
pub use handlers::peer_api;

use std::{
    net::{Ipv4Addr, Ipv6Addr, SocketAddr},
    path::{Path, PathBuf},
    str::FromStr,
    sync::Arc,
    sync::atomic::AtomicU64,
};

use axum::{
    Router,
    routing::{delete, get, post},
};

use futures_util::StreamExt;
use iroh::{
    Endpoint, SecretKey,
    endpoint::{BindOpts, presets},
    protocol::Router as IrohRouter,
};
use iroh_blobs::{ALPN as BLOBS_ALPN, BlobsProtocol, api::Store as BlobsStore, store::fs::FsStore};
use iroh_docs::{ALPN as DOCS_ALPN, api::DocsApi, protocol::Docs};
use iroh_gossip::{ALPN as GOSSIP_ALPN, net::Gossip};
use utoipa::OpenApi;

use activity::{
    ActivityEvent, ActivityEventKind, ActivityStore, activity_list, build_activity_event,
};
use api_types::*;
use auth::{AuthHook, AuthMode};
use config::AppConfig;
use fs::WatcherManager;
use mirror_state::MirrorStateStore;
use peer_api::{
    PeerGrantResponse, PeerGrantUpdateInput, PeerRevokeInput, PeerRevokeResponse,
    PeerSessionResponse, PeerShareRevokeInput, ShareCapability, SharePeerResponse,
    peer_grant_update, peer_revoke, peer_share_revoke, peers_list, share_peers,
};
use store::content_provider_registry::{ContentProviderRegistry, DownloadStatsTracker};
use sync::ReadSyncManager;
use ticket_policy::{TicketConstraint, TicketPolicyEngine, TicketStatus};
use ticket_store::SqliteTicketStore;

use handlers::entitlements::{entitlement_revoke, entitlements_list};
use handlers::invites::{invite_create, invite_list, invite_redeem};
use handlers::meta::{content_providers_list, mounts_list, node_info, openapi_json};
use handlers::shares::{
    conflict_resolve, conflict_resolve_all, share_compat, share_conflicts, share_create,
    share_remove, share_sync_progress, shares_list, start_bidirectional_sync,
    start_read_sync_background, validate_path,
};
use handlers::tickets::{
    issued_tickets_list, joined_tickets_list, ticket_revoke, ticket_update_constraints,
};
use handlers::trust::{trust_discoverable, trust_grant, trust_grants_list, trust_revoke};
use services::compaction::{self, IdleTracker};
use services::peer_service;

pub use handlers::meta::{openapi_json_pretty, openapi_json_value};

// ── Shared application state ─────────────────────────────────────────────────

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
    pub ticket_seq: Arc<AtomicU64>,
    pub content_providers: ContentProviderRegistry,
    pub download_stats: DownloadStatsTracker,
    pub content_downloader: iroh_blobs::api::downloader::Downloader,
    pub blob_share_index: blob_auth::BlobShareIndex,
    /// Notifies the enforcement task when a new entitlement with an expiry is created.
    pub expiry_notify: Arc<tokio::sync::Notify>,
    /// Idle-detection state for the event-stream compaction loop.
    pub compaction_tracker: Arc<IdleTracker>,
}

/// Handles returned from [`create_app`] for graceful shutdown in the caller.
pub struct ServerHandles {
    pub endpoint: Endpoint,
    pub watchers: WatcherManager,
    pub read_sync: Arc<ReadSyncManager>,
    iroh_router: IrohRouter,
    auth_enforce_handle: tokio::task::JoinHandle<()>,
    blob_auth_handle: tokio::task::JoinHandle<()>,
    compaction_handle: tokio::task::JoinHandle<()>,
}

#[derive(OpenApi)]
#[openapi(
    modifiers(&SecurityAddon),
    security(("adminToken" = [])),
    paths(
        handlers::meta::openapi_json,
        handlers::meta::node_info,
        handlers::meta::mounts_list,
        handlers::meta::content_providers_list,
        activity::activity_list,
        peer_api::peers_list,
        peer_api::peer_revoke,
        peer_api::share_peers,
        peer_api::peer_grant_update,
        peer_api::peer_share_revoke,
        handlers::shares::shares_list,
        handlers::tickets::issued_tickets_list,
        handlers::tickets::joined_tickets_list,
        handlers::tickets::ticket_revoke,
        handlers::tickets::ticket_update_constraints,
        handlers::entitlements::entitlements_list,
        handlers::entitlements::entitlement_revoke,
        handlers::shares::share_create,
        handlers::shares::validate_path,
        handlers::shares::share_remove,
        handlers::shares::share_sync_progress,
        handlers::shares::share_conflicts,
        handlers::shares::share_compat,
        handlers::shares::conflict_resolve,
        handlers::shares::conflict_resolve_all,
        handlers::invites::invite_create,
        handlers::invites::invite_list,
        handlers::invites::invite_redeem,
        handlers::trust::trust_grant,
        handlers::trust::trust_revoke,
        handlers::trust::trust_grants_list,
        handlers::trust::trust_discoverable,
        handlers::admin::compact_now
    ),
    components(schemas(
        NodeAddrResponse,
        NodeInfoResponse,
        MountInfoResponse,
        ActivityEvent,
        ActivityEventKind,
        PeerSessionResponse,
        PeerRevokeInput,
        PeerRevokeResponse,
        PeerGrantUpdateInput,
        PeerGrantResponse,
        PeerShareRevokeInput,
        ShareCapability,
        SharePeerResponse,
        IssuedTicketRecord,
        JoinedTicketRecord,
        TicketRevokeInput,
        TicketConstraintUpdateInput,
        EntitlementRecord,
        EntitlementRevokeInput,
        EntitlementListQuery,
        Share,
        ShareCreateInput,
        ValidatePathInput,
        ValidatePathResponse,
        ShareRemoveInput,
        ShareSyncProgressResponse,
        SyncConflictRecord,
        CompatEntryRecord,
        crate::sync::NameMappingReason,
        ConflictResolveInput,
        ConflictResolveResponse,
        ConflictResolveStrategy,
        BulkConflictResolveInput,
        BulkConflictResolveResponse,
        SyncPhase,
        PathPurpose,
        mirror_state::ConflictKind,
        InviteCreateInput,
        InviteCreateResponse,
        InviteListItem,
        InviteRedeemInput,
        TicketConstraint,
        TicketStatus,
        ErrorResponse,
        store::content_provider_registry::ProviderStats,
        handlers::trust::TrustGrantInput,
        handlers::trust::TrustRevokeInput,
        services::trust_service::OutgoingTrustGrant,
        services::trust_service::DiscoverableEntry,
        domain::trust_reducer::TrustCaps,
        store::event_store::CompactionStats
    )),
    tags(
        (name = "api", description = "Kinhive backend HTTP API")
    )
)]
struct ApiDoc;

/// Declares the bearer-token scheme that gates every documented route.
struct SecurityAddon;

impl utoipa::Modify for SecurityAddon {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        if let Some(components) = openapi.components.as_mut() {
            components.add_security_scheme(
                "adminToken",
                utoipa::openapi::security::SecurityScheme::Http(
                    utoipa::openapi::security::HttpBuilder::new()
                        .scheme(utoipa::openapi::security::HttpAuthScheme::Bearer)
                        .bearer_format("opaque")
                        .build(),
                ),
            );
        }
    }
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
        self.read_sync.stop_all().await;
        self.watchers.stop_all().await;
        let _ = self.iroh_router.shutdown().await;
        self.endpoint.close().await;
    }
}

// ── App factory ──────────────────────────────────────────────────────────────

/// Create the Axum [`Router`] backed by a fully initialised Iroh node.
///
/// `auth_hook` is installed on the Iroh endpoint and then stored on the shared
/// state so HTTP handlers can inspect/mutate the whitelist.
pub async fn create_app(
    data_dir: PathBuf,
    auth_hook: AuthHook,
) -> anyhow::Result<(Router, ServerHandles)> {
    let (app, handles, _) = create_app_with_state(data_dir, auth_hook).await?;
    Ok((app, handles))
}

pub async fn create_app_with_state(
    data_dir: PathBuf,
    auth_hook: AuthHook,
) -> anyhow::Result<(Router, ServerHandles, Arc<AppState>)> {
    let endpoint = build_endpoint(&data_dir, auth_hook.clone()).await?;
    create_app_from_endpoint(data_dir, auth_hook, endpoint).await
}

/// File name of the persisted node identity key inside the Iroh data dir.
const NODE_SECRET_KEY_FILE: &str = "secret.key";

/// Load the node's Iroh secret key from `<data_dir>/secret.key`, generating and
/// persisting it on first run.
///
/// The key is the node's stable cryptographic identity: tickets, entitlements
/// and trust grants reference the derived node id, so it must survive restarts.
/// The file holds exactly 32 raw bytes ([`SecretKey::to_bytes`]), written
/// atomically with mode `0600`. A file of the wrong length is a hard error —
/// never silently regenerate (that would silently change the node identity).
pub fn load_or_create_secret_key(data_dir: &Path) -> anyhow::Result<SecretKey> {
    let path = data_dir.join(NODE_SECRET_KEY_FILE);
    match std::fs::read(&path) {
        Ok(bytes) => {
            let raw: [u8; 32] = bytes.as_slice().try_into().map_err(|_| {
                anyhow::anyhow!(
                    "corrupt node secret key {}: expected 32 bytes, found {}",
                    path.display(),
                    bytes.len()
                )
            })?;
            Ok(SecretKey::from_bytes(&raw))
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            let key = SecretKey::generate();
            std::fs::create_dir_all(data_dir)?;
            write_secret_key_atomic(&path, &key)?;
            tracing::info!(
                path = %path.display(),
                node_id = %key.public(),
                "generated new node identity key"
            );
            Ok(key)
        }
        Err(err) => Err(anyhow::anyhow!(
            "cannot read node secret key {}: {err}",
            path.display()
        )),
    }
}

/// Write the secret key to `path` atomically (temp file + rename) with `0600`
/// permissions.
fn write_secret_key_atomic(path: &Path, key: &SecretKey) -> anyhow::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;

    let tmp = path.with_extension("key.tmp");
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&tmp)?;
    file.write_all(&key.to_bytes())?;
    file.sync_all()?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

/// Parse the optional pinned Iroh QUIC/UDP port from `IROH_BIND_PORT`.
///
/// Missing, invalid, or `0` values fall back to `None` (ephemeral port),
/// matching the silent-fallback convention of [`config::AppConfig::from_env`].
fn iroh_bind_port_from_env() -> Option<u16> {
    parse_bind_port(std::env::var("IROH_BIND_PORT").ok())
}

/// Parse a raw `IROH_BIND_PORT` value into a pinned port.
fn parse_bind_port(raw: Option<String>) -> Option<u16> {
    raw?.parse::<u16>().ok().filter(|port| *port != 0)
}

/// Build the production Iroh endpoint (relay + n0 discovery via [`presets::N0`])
/// with the node identity persisted under `data_dir`.
///
/// When `IROH_BIND_PORT` is set, the QUIC/UDP sockets are pinned to that port on
/// all interfaces (IPv4 required, IPv6 best-effort) so the node can sit behind a
/// static port forward and accept direct peer connections instead of relying on
/// hole punching or relay fallback.
async fn build_endpoint(data_dir: &Path, auth_hook: AuthHook) -> anyhow::Result<Endpoint> {
    let secret_key = load_or_create_secret_key(data_dir)?;
    tracing::info!(node_id = %secret_key.public(), "iroh node identity ready");
    let mut builder = Endpoint::builder(presets::N0)
        .hooks(auth_hook)
        .secret_key(secret_key);
    if let Some(port) = iroh_bind_port_from_env() {
        tracing::info!(port, "pinning iroh QUIC/UDP sockets to configured port");
        builder = builder
            .clear_ip_transports()
            .bind_addr(SocketAddr::from((Ipv4Addr::UNSPECIFIED, port)))
            .map_err(|err| anyhow::anyhow!("invalid IROH_BIND_PORT {port}: {err}"))?
            .bind_addr_with_opts(
                SocketAddr::from((Ipv6Addr::UNSPECIFIED, port)),
                BindOpts::default().set_is_required(false),
            )
            .map_err(|err| anyhow::anyhow!("invalid IROH_BIND_PORT {port}: {err}"))?;
    }
    Ok(builder.bind().await?)
}

/// Like [`create_app_with_state`] but accepts a pre-built [`Endpoint`].
/// Useful in tests to control relay mode, key pairs, etc.
pub async fn create_app_from_endpoint(
    data_dir: PathBuf,
    auth_hook: AuthHook,
    endpoint: Endpoint,
) -> anyhow::Result<(Router, ServerHandles, Arc<AppState>)> {
    std::fs::create_dir_all(&data_dir)?;
    std::fs::create_dir_all(data_dir.join("blobs"))?;
    std::fs::create_dir_all(data_dir.join("docs"))?;

    // The blob store's garbage collector executes staged Space reclamations:
    // the store exposes no on-demand sweep entry point.
    let blob_reclaim = Arc::new(services::blob_reclaim::BlobReclaim::new());
    let blobs_dir = data_dir.join("blobs");
    let mut blob_options = iroh_blobs::store::fs::options::Options::new(&blobs_dir);
    blob_options.gc = Some(blob_reclaim.gc_config());
    let fs_store = FsStore::load_with_opts(blobs_dir.join("blobs.db"), blob_options).await?;
    let blobs_store: BlobsStore = fs_store.into();

    let gossip = Gossip::builder().spawn(endpoint.clone());

    let docs = Docs::persistent(data_dir.join("docs"))
        .spawn(endpoint.clone(), blobs_store.clone(), gossip.clone())
        .await?;

    let docs_api = Arc::new(docs.api().clone());
    let mirror_state =
        Arc::new(MirrorStateStore::load(data_dir.join("mirror_state.sqlite3")).await?);

    let read_sync = Arc::new(ReadSyncManager::new());

    let config = AppConfig::from_env();
    config.log_effective();

    let ticket_store = Arc::new(
        SqliteTicketStore::load_with_threshold(
            data_dir.join("tickets.sqlite3"),
            config.store_snapshot_threshold,
        )
        .await?,
    );
    let policy_engine = Arc::new(TicketPolicyEngine::new().map_err(|e| anyhow::anyhow!(e))?);
    let ticket_seq_start = ticket_store.next_seq().await.unwrap_or(1);

    // Attach grant store for defence-in-depth checking in Strict mode.
    // Setting unconditionally is safe: Open mode never consults the store.
    auth_hook.set_grant_store(ticket_store.clone());

    ticket_store.rebuild_projection_caches().await?;

    ticket_store
        .rebuild_auth_whitelist_from_peer_state_cache(&auth_hook)
        .await?;

    // Register all iroh sub-protocols so the router can route incoming QUIC
    // connections by ALPN.
    let entitlement_handler = Arc::new(entitlement_claim::EntitlementClaimHandler::new(
        ticket_store.clone(),
        auth_hook.clone(),
        policy_engine.clone(),
    ));
    // Create blob-level authorization handler.
    let blob_share_index = blob_auth::BlobShareIndex::new();
    let (blob_event_sender, blob_auth_handle) = blob_auth::create_blob_auth_sender(
        blob_share_index.clone(),
        ticket_store.clone(),
        blob_auth::InternalBlobAllowList::default(),
    );

    let content_providers = ContentProviderRegistry::new();

    let iroh_router = IrohRouter::builder(endpoint.clone())
        .accept(
            BLOBS_ALPN,
            Arc::new(BlobsProtocol::new(&blobs_store, Some(blob_event_sender))),
        )
        .accept(GOSSIP_ALPN, Arc::new(gossip.clone()))
        .accept(DOCS_ALPN, Arc::new(docs.clone()))
        .accept(
            entitlement_claim::ENTITLEMENT_CLAIM_ALPN,
            entitlement_handler,
        )
        .accept(
            trust_announce::TRUST_ANNOUNCE_ALPN,
            Arc::new(trust_announce::TrustAnnounceHandler::new(
                ticket_store.clone(),
                endpoint.id().to_string(),
            )),
        )
        .accept(
            content_announce::CONTENT_ANNOUNCE_ALPN,
            Arc::new(content_announce::ContentAnnounceHandler::new(
                content_providers.clone(),
                ticket_store.clone(),
                endpoint.id().to_string(),
            )),
        )
        .spawn();

    let watcher_manager = WatcherManager::new(
        docs_api.clone(),
        mirror_state.clone(),
        blob_share_index.clone(),
    );

    let max_activity_events = config.store_max_activity_events;

    let content_downloader = crate::sync::multi_source_download::build_content_downloader(
        &blobs_store,
        &endpoint,
        &config,
    );
    let state = Arc::new(AppState {
        config,
        endpoint: endpoint.clone(),
        our_node_id: endpoint.id().to_string(),
        docs: docs_api,
        blobs: blobs_store,
        watchers: watcher_manager.clone(),
        auth: auth_hook,
        mirror_state,
        read_sync: read_sync.clone(),
        ticket_store,
        policy_engine,
        activity_store: Arc::new(tokio::sync::Mutex::new(ActivityStore::new(
            max_activity_events,
        ))),
        ticket_seq: Arc::new(AtomicU64::new(ticket_seq_start)),
        content_providers,
        download_stats: DownloadStatsTracker::new(),
        content_downloader,
        blob_share_index,
        expiry_notify: Arc::new(tokio::sync::Notify::new()),
        compaction_tracker: Arc::new(IdleTracker::new()),
    });
    blob_reclaim.attach(&state);

    // Removal projection for startup resume: a share whose sync event stream
    // recorded `AllSyncStopped` is removed and must not resume as a live space
    // (SPACE-004). Read failures fall back to an empty set so live shares keep
    // resuming (Stories 85/103).
    let removed_share_ids = state
        .ticket_store
        .removed_share_ids()
        .await
        .unwrap_or_else(|err| {
            tracing::error!(error = %err, "failed to load the removal projection");
            std::collections::BTreeSet::new()
        });

    // Re-establish live doc sync for previously joined shares: re-import each
    // stored doc ticket and `start_sync` it. Startup keeps this first so the
    // doc readers below index resumed doc state; open ordering alone never
    // gates sync, since the docs actor upgrades `state.sync |= opts.sync` on
    // any later open and a plain open cannot block a later `start_sync()`.
    crate::handlers::join_pipeline::resume_joined_doc_syncs(&state, &removed_share_ids).await;

    // Live sync registration is in-memory in the iroh-docs engine, so owned
    // shares (registered by `doc.share()` at ticket issuance) need it restored
    // here as well.
    services::share_service::resume_local_doc_syncs(&state.docs, &removed_share_ids).await;

    // Deny-by-default: rebuild the hash → share index from the persisted doc
    // manifests before the router accepts connections, so blob authorization
    // never serves from an empty index. Runs after the sync resume above so it
    // indexes the resumed doc state.
    let indexed_hashes = services::share_service::rebuild_blob_share_index(
        &state.docs,
        &state.blob_share_index,
        &removed_share_ids,
    )
    .await?;
    tracing::info!(
        indexed_hashes,
        "blob share index rebuilt from doc manifests"
    );

    // Restore background sync workers. Write-capable spaces go through
    // start_bidirectional_sync so read-sync waits for the watcher baseline scan.
    let mut write_doc_ids = std::collections::HashSet::new();
    if let Ok(mut list) = state.docs.list().await {
        while let Some(Ok((doc_id, capability))) = list.next().await {
            if matches!(capability, iroh_docs::CapabilityKind::Write) {
                write_doc_ids.insert(doc_id);
            }
        }
    }
    if let Ok(configs) = state.mirror_state.list_read_mirror_configs().await {
        for cfg in configs {
            if removed_share_ids.contains(&cfg.share_id) {
                continue;
            }
            match iroh_docs::NamespaceId::from_str(&cfg.share_id) {
                Ok(doc_id) => {
                    if write_doc_ids.contains(&doc_id) {
                        start_bidirectional_sync(
                            state.clone(),
                            doc_id,
                            PathBuf::from(cfg.root_path),
                            "startup",
                        )
                        .await;
                    } else {
                        start_read_sync_background(
                            state.clone(),
                            doc_id,
                            PathBuf::from(cfg.root_path),
                        )
                        .await;
                    }
                }
                Err(err) => {
                    tracing::warn!(share_id = %cfg.share_id, error = %err, "skipping invalid persisted share id");
                }
            }
        }
    }

    // Start periodic authorization enforcement (entitlement expiry cascade).
    let auth_enforce_handle = peer_service::start_authorization_enforcement_loop(
        state.clone(),
        state.config.auth_enforcement_interval,
    )
    .await;

    // Start periodic event-stream compaction (idle detector).
    let compaction_handle = compaction::start_compaction_loop(state.clone());

    let middleware_state = state.clone();
    let app = Router::new()
        .route("/api/openapi.json", get(openapi_json))
        .route("/api/nodeInfo", get(node_info))
        .route("/api/mounts", get(mounts_list))
        .route("/api/contentProviders", get(content_providers_list))
        .route("/api/activity", get(activity_list))
        .route("/api/peers", get(peers_list))
        .route("/api/peers/revoke", post(peer_revoke))
        .route("/api/peers/grant", post(peer_grant_update))
        .route("/api/peers/revokeShare", post(peer_share_revoke))
        .route("/api/sharePeers", get(share_peers))
        .route("/api/sharesList", get(shares_list))
        .route("/api/tickets/issued", get(issued_tickets_list))
        .route("/api/tickets/joined", get(joined_tickets_list))
        .route("/api/tickets/revoke", post(ticket_revoke))
        .route("/api/tickets/constraints", post(ticket_update_constraints))
        .route("/api/entitlements", get(entitlements_list))
        .route("/api/entitlements/revoke", post(entitlement_revoke))
        .route("/api/shareCreate", post(share_create))
        .route("/api/validatePath", post(validate_path))
        .route("/api/shareRemove", post(share_remove))
        .route("/api/shareSyncProgress", get(share_sync_progress))
        .route("/api/shareConflicts", get(share_conflicts))
        .route("/api/shares/{id}/compat", get(share_compat))
        .route("/api/conflicts/resolve", post(conflict_resolve))
        .route("/api/conflicts/resolve-all", post(conflict_resolve_all))
        .route("/api/invites/create", post(invite_create))
        .route("/api/invites/list", get(invite_list))
        .route("/api/invites/redeem", post(invite_redeem))
        .route("/api/trust/grant", post(trust_grant))
        .route("/api/trust/grant", delete(trust_revoke))
        .route("/api/trust/grants", get(trust_grants_list))
        .route("/api/trust/discoverable", get(trust_discoverable))
        .route("/api/admin/compact", post(handlers::admin::compact_now))
        .layer(axum::middleware::from_fn(
            move |request: axum::extract::Request, next: axum::middleware::Next| {
                let state = middleware_state.clone();
                async move {
                    state.compaction_tracker.touch_api();
                    next.run(request).await
                }
            },
        ))
        .with_state(state.clone());

    let admin_token: Arc<str> = Arc::from(admin_token::load_or_create_admin_token(&data_dir)?);
    let app = admin_token::admin_auth_layer(app, admin_token);

    Ok((
        app,
        ServerHandles {
            endpoint,
            watchers: watcher_manager,
            read_sync,
            iroh_router,
            auth_enforce_handle,
            blob_auth_handle,
            compaction_handle,
        },
        state,
    ))
}

/// Host or interface the HTTP control-plane listener binds to.
///
/// Defaults to dual-stack loopback (`127.0.0.1` and `::1`): the web proxy
/// reaches the backend over loopback, and anything else must opt in explicitly
/// (e.g. `::` for a dual-stack container network).
/// Spec: specs/operator-auth.md § "Network Binding"
fn stats_bind_hosts(raw: Option<String>) -> Vec<String> {
    let hosts: Vec<String> = raw
        .into_iter()
        .flat_map(|value| value.split(',').map(str::to_string).collect::<Vec<_>>())
        .map(|part| part.trim().to_string())
        .filter(|part| !part.is_empty())
        .collect();
    if hosts.is_empty() {
        vec!["127.0.0.1".to_string(), "::1".to_string()]
    } else {
        hosts
    }
}

/// Run the production server (reads config from environment).
pub async fn run() -> anyhow::Result<()> {
    use tokio::net::TcpListener;
    use tracing_subscriber::EnvFilter;

    // Initialize tracing subscriber with RUST_LOG env filter.
    // Default: info for kinhive_backend, warn for dependencies.
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("kinhive_backend=info,warn")),
        )
        .init();

    let workspace_root = std::env::current_dir()?;
    let _ = dotenvy::from_filename(workspace_root.join("packages/backend/.env.local"));

    let data_dir = match std::env::var("IROH_DATA_DIR") {
        Ok(val) => {
            let p = PathBuf::from(&val);
            if p.is_absolute() {
                p
            } else {
                workspace_root.join(p)
            }
        }
        Err(_) => workspace_root.join(".data/iroh"),
    };

    // IROH_PEER_WHITELIST=strict enables the post-handshake whitelist.
    // Default is open because the ticket-join flow only populates one side of
    // the whitelist, which would block the owner from accepting the joiner's
    // reverse sync connection. iroh-docs' own capability validation is the
    // real security boundary.
    let auth_mode = match std::env::var("IROH_PEER_WHITELIST") {
        Ok(value) if value.eq_ignore_ascii_case("strict") => AuthMode::Strict,
        _ => AuthMode::Open,
    };
    let auth_hook = AuthHook::with_mode(auth_mode);
    match auth_mode {
        AuthMode::Open => {
            tracing::info!(
                "auth: open mode - iroh connections accepted, capability validation by iroh-docs"
            );
        }
        AuthMode::Strict => {
            tracing::info!("auth: strict mode - peers must be admitted via ticket join");
        }
    }
    let (app, handles) = create_app(data_dir, auth_hook).await?;

    let port = std::env::var("BACKEND_STATS_PORT")
        .unwrap_or_else(|_| "46815".to_string())
        .parse::<u16>()
        .unwrap();
    let hosts = stats_bind_hosts(std::env::var("BACKEND_STATS_HOST").ok());
    let mut serve_tasks = Vec::with_capacity(hosts.len());
    let (shutdown_tx, shutdown_rx) = tokio::sync::watch::channel(false);
    for host in &hosts {
        let listener = TcpListener::bind((host.as_str(), port)).await?;
        tracing::info!(%host, port, "backend API server listening");
        let app = app.clone();
        let mut shutdown_rx = shutdown_rx.clone();
        serve_tasks.push(tokio::spawn(async move {
            axum::serve(listener, app)
                .with_graceful_shutdown(async move {
                    let _ = shutdown_rx.wait_for(|stop| *stop).await;
                })
                .await
        }));
    }

    shutdown_signal()
        .await
        .expect("failed to install shutdown signal handler");
    let _ = shutdown_tx.send(true);
    for task in serve_tasks {
        match task.await {
            Ok(Ok(())) => {}
            Ok(Err(err)) => tracing::error!(%err, "backend API server error"),
            Err(err) => tracing::error!(%err, "backend API server task panicked"),
        }
    }

    tracing::info!("shutting down");
    handles.close().await;

    Ok(())
}

/// Wait for a shutdown request: CTRL+C, or SIGTERM where the platform has it
/// (a container stop sends SIGTERM, never CTRL+C).
async fn shutdown_signal() -> std::io::Result<()> {
    #[cfg(unix)]
    {
        let mut sigterm =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
        tokio::select! {
            result = tokio::signal::ctrl_c() => result,
            _ = sigterm.recv() => Ok(()),
        }
    }
    #[cfg(not(unix))]
    {
        tokio::signal::ctrl_c().await
    }
}

#[cfg(test)]
mod tests {
    use super::{load_or_create_secret_key, parse_bind_port, stats_bind_hosts};

    /// The control-plane listeners default to dual-stack loopback.
    /// Spec: specs/operator-auth.md § "Network Binding" [OPAUTH-007]
    #[test]
    fn stats_bind_hosts_default_to_dual_loopback() {
        assert_eq!(stats_bind_hosts(None), ["127.0.0.1", "::1"]);
        assert_eq!(stats_bind_hosts(Some(String::new())), ["127.0.0.1", "::1"]);
        assert_eq!(
            stats_bind_hosts(Some("  ".to_string())),
            ["127.0.0.1", "::1"]
        );
        assert_eq!(
            stats_bind_hosts(Some(" , ".to_string())),
            ["127.0.0.1", "::1"]
        );
    }

    /// Explicit bind hosts win — a single address or a comma-separated list
    /// (e.g. `::` for a dual-stack container network).
    /// Spec: specs/operator-auth.md § "Network Binding" [OPAUTH-007]
    #[test]
    fn stats_bind_hosts_honour_explicit_values() {
        assert_eq!(stats_bind_hosts(Some("0.0.0.0".to_string())), ["0.0.0.0"]);
        assert_eq!(stats_bind_hosts(Some("::".to_string())), ["::"]);
        assert_eq!(
            stats_bind_hosts(Some(" localhost ".to_string())),
            ["localhost"]
        );
        assert_eq!(
            stats_bind_hosts(Some("0.0.0.0, ::".to_string())),
            ["0.0.0.0", "::"]
        );
    }

    /// A configured port parses through.
    /// Spec: specs/endpoint-runtime.md § "UDP Bind Port Pinning" [IROH-001]
    #[test]
    fn parse_bind_port_accepts_valid_port() {
        assert_eq!(parse_bind_port(Some("20123".to_string())), Some(20123));
        assert_eq!(parse_bind_port(Some("1".to_string())), Some(1));
        assert_eq!(parse_bind_port(Some("65535".to_string())), Some(65535));
    }

    /// Missing, invalid, or `0` values keep the ephemeral-port default.
    /// Spec: specs/endpoint-runtime.md § "UDP Bind Port Pinning" [IROH-002]
    #[test]
    fn parse_bind_port_falls_back_to_ephemeral_default() {
        assert_eq!(parse_bind_port(None), None);
        assert_eq!(parse_bind_port(Some(String::new())), None);
        assert_eq!(parse_bind_port(Some("abc".to_string())), None);
        assert_eq!(parse_bind_port(Some("65536".to_string())), None);
        assert_eq!(parse_bind_port(Some("-1".to_string())), None);
        assert_eq!(parse_bind_port(Some("0".to_string())), None);
    }

    /// First run generates and persists the key; later runs load the same one.
    /// Spec: specs/endpoint-runtime.md § "Node Identity Persistence" [IROH-003]
    #[test]
    fn load_or_create_secret_key_persists_identity() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let first = load_or_create_secret_key(dir.path())?;
        let second = load_or_create_secret_key(dir.path())?;
        assert_eq!(first.public(), second.public());
        assert_eq!(std::fs::read(dir.path().join("secret.key"))?.len(), 32);
        Ok(())
    }

    /// The key file is readable only by the owner.
    /// Spec: specs/endpoint-runtime.md § "Node Identity Persistence" [IROH-003]
    #[test]
    #[cfg(unix)]
    fn load_or_create_secret_key_file_is_0600() -> anyhow::Result<()> {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir()?;
        let _ = load_or_create_secret_key(dir.path())?;
        let mode = std::fs::metadata(dir.path().join("secret.key"))?
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
        Ok(())
    }

    /// A corrupt (wrong-length) key file is a hard error, never a silent
    /// regenerate that would change identity.
    /// Spec: specs/endpoint-runtime.md § "Node Identity Persistence" [IROH-004]
    #[test]
    fn load_or_create_secret_key_rejects_corrupt_file() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        std::fs::write(dir.path().join("secret.key"), b"short")?;
        let err = load_or_create_secret_key(dir.path()).unwrap_err();
        assert!(
            err.to_string().contains("expected 32 bytes"),
            "unexpected error: {err}"
        );
        Ok(())
    }

    /// Fresh data dirs get fresh identities.
    /// Spec: specs/endpoint-runtime.md § "Node Identity Persistence" [IROH-003]
    #[test]
    fn load_or_create_secret_key_distinct_dirs_distinct_ids() -> anyhow::Result<()> {
        let a = tempfile::tempdir()?;
        let b = tempfile::tempdir()?;
        assert_ne!(
            load_or_create_secret_key(a.path())?.public(),
            load_or_create_secret_key(b.path())?.public()
        );
        Ok(())
    }
}
