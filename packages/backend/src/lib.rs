pub mod activity;
pub mod auth;
pub mod fs;
pub mod mirror_state;
pub mod peer_api;
pub mod permissions;
pub mod reconciler;
pub mod sync;
pub mod trusted_peers;

use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    str::FromStr,
    sync::Arc,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

use axum::{
    Json, Router,
    extract::State,
    http::StatusCode,
    routing::{get, post},
};
use bytes::Bytes;
use futures_util::StreamExt;
use iroh::{Endpoint, endpoint::presets, protocol::Router as IrohRouter};
use iroh_blobs::{ALPN as BLOBS_ALPN, BlobsProtocol, api::Store as BlobsStore, store::fs::FsStore};
use iroh_docs::{ALPN as DOCS_ALPN, api::DocsApi, protocol::Docs, store::Query};
use iroh_gossip::{ALPN as GOSSIP_ALPN, net::Gossip};
use serde::{Deserialize, Serialize};
use trusted_peers::TrustedPeersStore;
use utoipa::{OpenApi, ToSchema};

use activity::{
    ActivityEvent, ActivityEventKind, ActivityStore, activity_list, build_activity_event,
};
use auth::{AuthHook, AuthMode};
use fs::{
    MountDescriptor, RootPathPurpose, WatcherManager, load_mount_descriptors, validate_root_path,
};
use mirror_state::{MirrorStateStore, PathKind};
use peer_api::{
    PeerRevokeInput, PeerRevokeResponse, PeerSessionResponse, ShareCapability, SharePeerResponse,
    peer_revoke, peers_list, share_peers,
};
use permissions::PermissionStore;
use reconciler::{IncomingManifestEntry, ReconcilerConfig};
use sync::{FsApplyResultKind, FsApplyWork, ReadSyncManager};

const SHARE_JOIN_IMPORT_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, ToSchema)]
#[serde(rename_all = "lowercase")]
enum TicketStatus {
    Pending,
    Claimed,
    Expired,
    Revoked,
}

#[derive(Serialize, Clone, ToSchema)]
struct IssuedTicketRecord {
    id: String,
    #[serde(rename = "shareId")]
    share_id: String,
    mode: String,
    ticket: String,
    status: TicketStatus,
    #[serde(rename = "createdAt")]
    created_at: String,
    #[serde(rename = "expiresAt")]
    expires_at: Option<String>,
    #[serde(rename = "oneTime")]
    one_time: bool,
}

#[derive(Serialize, Clone, ToSchema)]
struct JoinedTicketRecord {
    id: String,
    #[serde(rename = "shareId")]
    share_id: String,
    ticket: String,
    #[serde(rename = "joinedAt")]
    joined_at: String,
    #[serde(rename = "rootPath")]
    root_path: Option<String>,
    #[serde(rename = "issuedTicketId")]
    issued_ticket_id: Option<String>,
}

#[derive(Default)]
struct TicketStore {
    issued: Vec<IssuedTicketRecord>,
    joined: Vec<JoinedTicketRecord>,
}

impl TicketStore {
    fn expire_due_and_cleanup(&mut self) {
        let now = chrono::Utc::now();
        for t in &mut self.issued {
            if t.status != TicketStatus::Pending {
                continue;
            }
            let Some(expires_at) = &t.expires_at else {
                continue;
            };
            if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(expires_at)
                && dt.with_timezone(&chrono::Utc) <= now
            {
                t.status = TicketStatus::Expired;
            }
        }

        // Drop expired one-time tickets that were never claimed.
        let referenced_ticket_ids: HashSet<String> = self
            .joined
            .iter()
            .filter_map(|j| j.issued_ticket_id.clone())
            .collect();

        self.issued
            .retain(|t| t.status != TicketStatus::Expired || referenced_ticket_ids.contains(&t.id));
    }
}

// ── Shared application state ─────────────────────────────────────────────────

#[derive(Clone)]
pub struct AppState {
    pub endpoint: Endpoint,
    pub docs: Arc<DocsApi>,
    pub blobs: BlobsStore,
    pub watchers: WatcherManager,
    pub auth: AuthHook,
    pub mirror_state: Arc<MirrorStateStore>,
    pub read_sync: Arc<ReadSyncManager>,
    pub trusted_peers: Arc<TrustedPeersStore>,
    pub permissions: Arc<PermissionStore>,
    ticket_store: Arc<tokio::sync::Mutex<TicketStore>>,
    pub(crate) activity_store: Arc<tokio::sync::Mutex<ActivityStore>>,
    ticket_seq: Arc<AtomicU64>,
}

/// Handles returned from [`create_app`] for graceful shutdown in the caller.
pub struct ServerHandles {
    pub endpoint: Endpoint,
    pub watchers: WatcherManager,
    pub read_sync: Arc<ReadSyncManager>,
    iroh_router: IrohRouter,
}

#[derive(OpenApi)]
#[openapi(
    paths(
        openapi_json,
        node_info,
        mounts_list,
        activity::activity_list,
        peer_api::peers_list,
        peer_api::peer_revoke,
        peer_api::share_peers,
        shares_list,
        issued_tickets_list,
        joined_tickets_list,
        ticket_revoke,
        share_create,
        validate_path,
        share_ticket,
        share_join,
        share_remove,
        share_sync_progress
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
        ShareCapability,
        SharePeerResponse,
        IssuedTicketRecord,
        JoinedTicketRecord,
        TicketRevokeInput,
        Share,
        ShareCreateInput,
        ValidatePathInput,
        ValidatePathResponse,
        ShareTicketInput,
        ShareJoinInput,
        ShareRemoveInput,
        ShareSyncProgressResponse,
        TicketResponse,
        ErrorResponse
    )),
    tags(
        (name = "api", description = "Kinhive backend HTTP API")
    )
)]
struct ApiDoc;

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
    let endpoint = Endpoint::builder(presets::N0)
        .hooks(auth_hook.clone())
        .bind()
        .await?;
    create_app_from_endpoint(data_dir, auth_hook, endpoint).await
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

    let fs_store = FsStore::load(data_dir.join("blobs")).await?;
    let blobs_store: BlobsStore = fs_store.into();

    let gossip = Gossip::builder().spawn(endpoint.clone());

    let docs = Docs::persistent(data_dir.join("docs"))
        .spawn(endpoint.clone(), blobs_store.clone(), gossip.clone())
        .await?;

    let docs_api = Arc::new(docs.api().clone());
    let trusted_peers =
        Arc::new(TrustedPeersStore::load(data_dir.join("trusted_peers.json")).await?);
    let mirror_state =
        Arc::new(MirrorStateStore::load(data_dir.join("mirror_state.sqlite3")).await?);

    let permissions = Arc::new(PermissionStore::load(data_dir.join("permissions.json")).await?);
    let read_sync = Arc::new(ReadSyncManager::new());

    // Restore trusted peers discovered from prior ticket joins.
    for raw_id in trusted_peers.ids().await {
        match iroh::EndpointId::from_str(&raw_id) {
            Ok(id) => auth_hook.allow(id),
            Err(err) => eprintln!(
                "[auth] Skipping invalid persisted peer id '{}': {}",
                raw_id, err
            ),
        }
    }

    // Register all iroh sub-protocols so the router can route incoming QUIC
    // connections by ALPN.
    let iroh_router = IrohRouter::builder(endpoint.clone())
        .accept(BLOBS_ALPN, Arc::new(BlobsProtocol::new(&blobs_store, None)))
        .accept(GOSSIP_ALPN, Arc::new(gossip.clone()))
        .accept(DOCS_ALPN, Arc::new(docs.clone()))
        .spawn();

    // Re-start file watchers for any shares that already had a rootPath.
    let watcher_manager = WatcherManager::new(docs_api.clone());
    if let Ok(mut list) = docs_api.list().await {
        while let Some(Ok((doc_id, capability))) = list.next().await {
            if !matches!(capability, iroh_docs::CapabilityKind::Write) {
                continue;
            }
            if let Some(root_path) =
                read_meta(&docs_api, &blobs_store, &doc_id, "meta:rootPath").await
                && let Err(e) = watcher_manager
                    .start_watcher(doc_id, PathBuf::from(root_path))
                    .await
            {
                eprintln!("Failed to restore watcher for {}: {}", doc_id, e);
            }
        }
    }

    let state = Arc::new(AppState {
        endpoint: endpoint.clone(),
        docs: docs_api,
        blobs: blobs_store,
        watchers: watcher_manager.clone(),
        auth: auth_hook,
        mirror_state,
        read_sync: read_sync.clone(),
        trusted_peers,
        permissions,
        ticket_store: Arc::new(tokio::sync::Mutex::new(TicketStore::default())),
        activity_store: Arc::new(tokio::sync::Mutex::new(ActivityStore::default())),
        ticket_seq: Arc::new(AtomicU64::new(1)),
    });

    // Restore background read-mirror sync workers.
    if let Ok(configs) = state.mirror_state.list_read_mirror_configs().await {
        for cfg in configs {
            match iroh_docs::NamespaceId::from_str(&cfg.share_id) {
                Ok(doc_id) => {
                    start_read_sync_background(state.clone(), doc_id, PathBuf::from(cfg.root_path))
                        .await;
                }
                Err(err) => {
                    eprintln!(
                        "[read-sync] Skipping invalid persisted share id '{}': {}",
                        cfg.share_id, err
                    );
                }
            }
        }
    }

    let app = Router::new()
        .route("/api/openapi.json", get(openapi_json))
        .route("/api/nodeInfo", get(node_info))
        .route("/api/mounts", get(mounts_list))
        .route("/api/activity", get(activity_list))
        .route("/api/peers", get(peers_list))
        .route("/api/peers/revoke", post(peer_revoke))
        .route("/api/sharePeers", get(share_peers))
        .route("/api/sharesList", get(shares_list))
        .route("/api/tickets/issued", get(issued_tickets_list))
        .route("/api/tickets/joined", get(joined_tickets_list))
        .route("/api/tickets/revoke", post(ticket_revoke))
        .route("/api/shareCreate", post(share_create))
        .route("/api/validatePath", post(validate_path))
        .route("/api/shareTicket", post(share_ticket))
        .route("/api/shareJoin", post(share_join))
        .route("/api/shareRemove", post(share_remove))
        .route("/api/shareSyncProgress", get(share_sync_progress))
        .with_state(state.clone());

    Ok((
        app,
        ServerHandles {
            endpoint,
            watchers: watcher_manager,
            read_sync,
            iroh_router,
        },
        state,
    ))
}

/// Run the production server (reads config from environment).
pub async fn run() -> anyhow::Result<()> {
    use tokio::net::TcpListener;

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
            println!(
                "[auth] Open mode – iroh peer connections accepted; capability validation handled by iroh-docs."
            );
        }
        AuthMode::Strict => {
            println!(
                "[auth] Strict mode – peers must be admitted via ticket join (IROH_PEER_WHITELIST=strict)."
            );
        }
    }
    let (app, handles) = create_app(data_dir, auth_hook).await?;

    let port = std::env::var("BACKEND_STATS_PORT")
        .unwrap_or_else(|_| "46815".to_string())
        .parse::<u16>()
        .unwrap();
    let listener = TcpListener::bind(format!("0.0.0.0:{}", port)).await?;
    println!("Backend API server listening on http://localhost:{}", port);

    axum::serve(listener, app)
        .with_graceful_shutdown(async {
            tokio::signal::ctrl_c()
                .await
                .expect("failed to install CTRL+C handler");
        })
        .await?;

    println!("Shutting down...");
    handles.close().await;

    Ok(())
}

// ── Handlers ─────────────────────────────────────────────────────────────────

#[derive(Serialize, ToSchema)]
pub struct NodeAddrResponse {
    #[serde(rename = "nodeId")]
    pub node_id: String,
    #[serde(rename = "relayUrl")]
    pub relay_url: Option<String>,
    pub addresses: Vec<String>,
}

#[derive(Serialize, ToSchema)]
pub struct NodeInfoResponse {
    #[serde(rename = "nodeId")]
    pub node_id: String,
    #[serde(rename = "nodeAddr")]
    pub node_addr: NodeAddrResponse,
    #[serde(rename = "activeWatchers")]
    pub active_watchers: usize,
    #[serde(rename = "whitelistedPeers")]
    pub whitelisted_peers: usize,
}

#[derive(Serialize, ToSchema)]
struct ErrorResponse {
    error: String,
}

#[derive(Serialize, ToSchema)]
struct TicketResponse {
    id: String,
    ticket: String,
    status: TicketStatus,
    #[serde(rename = "createdAt")]
    created_at: String,
    #[serde(rename = "expiresAt")]
    expires_at: Option<String>,
    #[serde(rename = "oneTime")]
    one_time: bool,
}

#[derive(Serialize, ToSchema, Clone)]
struct MountInfoResponse {
    source: String,
    target: String,
    #[serde(rename = "fsType")]
    fs_type: String,
    #[serde(rename = "isReadOnly")]
    is_read_only: bool,
}

#[utoipa::path(
    get,
    path = "/api/openapi.json",
    responses((status = 200, description = "OpenAPI schema", body = serde_json::Value))
)]
async fn openapi_json() -> Json<serde_json::Value> {
    Json(serde_json::to_value(ApiDoc::openapi()).unwrap_or_else(|_| serde_json::json!({})))
}

#[utoipa::path(
    get,
    path = "/api/nodeInfo",
    responses((status = 200, description = "Node information", body = NodeInfoResponse))
)]
async fn node_info(State(state): State<Arc<AppState>>) -> Json<NodeInfoResponse> {
    let node_id = state.endpoint.id().to_string();
    let endpoint_addr = state.endpoint.addr();
    let relay_url = endpoint_addr.relay_urls().next().map(|u| u.to_string());
    let addresses: Vec<String> = endpoint_addr.ip_addrs().map(|a| a.to_string()).collect();
    let active_watchers = state.watchers.active_watcher_count().await;
    let whitelisted_peers = state.auth.peer_count();

    Json(NodeInfoResponse {
        node_id: node_id.clone(),
        node_addr: NodeAddrResponse {
            node_id,
            relay_url,
            addresses,
        },
        active_watchers,
        whitelisted_peers,
    })
}

fn load_mounts() -> anyhow::Result<Vec<MountInfoResponse>> {
    Ok(load_mount_descriptors()?
        .into_iter()
        .map(|mount: MountDescriptor| MountInfoResponse {
            source: mount.source,
            target: mount.target,
            fs_type: mount.fs_type,
            is_read_only: mount.is_read_only,
        })
        .collect())
}

#[utoipa::path(
    get,
    path = "/api/mounts",
    responses(
        (status = 200, description = "Mounted filesystems visible to this process", body = [MountInfoResponse]),
        (status = 500, description = "Failed to inspect mounts", body = ErrorResponse)
    )
)]
async fn mounts_list() -> Result<Json<Vec<MountInfoResponse>>, (StatusCode, Json<serde_json::Value>)>
{
    let mounts = load_mounts().map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": format!("failed to inspect mounts: {e}") })),
        )
    })?;

    Ok(Json(mounts))
}

fn next_ticket_id(state: &AppState) -> String {
    let seq = state.ticket_seq.fetch_add(1, Ordering::Relaxed);
    format!("ticket-{}", seq)
}

#[utoipa::path(
    get,
    path = "/api/tickets/issued",
    responses((status = 200, description = "List issued tickets", body = [IssuedTicketRecord]))
)]
async fn issued_tickets_list(State(state): State<Arc<AppState>>) -> Json<Vec<IssuedTicketRecord>> {
    let mut store = state.ticket_store.lock().await;
    store.expire_due_and_cleanup();
    Json(store.issued.clone())
}

#[utoipa::path(
    get,
    path = "/api/tickets/joined",
    responses((status = 200, description = "List joined tickets", body = [JoinedTicketRecord]))
)]
async fn joined_tickets_list(State(state): State<Arc<AppState>>) -> Json<Vec<JoinedTicketRecord>> {
    let store = state.ticket_store.lock().await;
    Json(store.joined.clone())
}

#[derive(Deserialize, ToSchema)]
struct TicketRevokeInput {
    id: String,
}

#[utoipa::path(
    post,
    path = "/api/tickets/revoke",
    request_body = TicketRevokeInput,
    responses(
        (status = 200, description = "Revoked or current ticket state", body = IssuedTicketRecord),
        (status = 404, description = "Ticket not found", body = ErrorResponse)
    )
)]
async fn ticket_revoke(
    State(state): State<Arc<AppState>>,
    Json(input): Json<TicketRevokeInput>,
) -> Result<Json<IssuedTicketRecord>, (StatusCode, Json<serde_json::Value>)> {
    let mut store = state.ticket_store.lock().await;
    store.expire_due_and_cleanup();

    let ticket = store
        .issued
        .iter_mut()
        .find(|record| record.id == input.id)
        .ok_or_else(|| {
            (
                StatusCode::NOT_FOUND,
                Json(serde_json::json!({ "error": "ticket not found" })),
            )
        })?;

    if ticket.status == TicketStatus::Pending {
        ticket.status = TicketStatus::Revoked;
    }
    let ticket_snapshot = ticket.clone();
    drop(store);

    if ticket_snapshot.status == TicketStatus::Revoked {
        state
            .record_activity(
                ActivityEventKind::TicketRevoked,
                format!("Revoked ticket {}", ticket_snapshot.id),
                Some(ticket_snapshot.share_id.clone()),
                None,
                Some(ticket_snapshot.id.clone()),
            )
            .await;
    }

    Ok(Json(ticket_snapshot))
}

/// Low-level metadata helper (used at startup before AppState is built).
pub async fn read_meta(
    docs: &DocsApi,
    blobs: &BlobsStore,
    doc_id: &iroh_docs::NamespaceId,
    key: &str,
) -> Option<String> {
    let doc = docs.open(*doc_id).await.ok()??;
    let entry = doc
        .get_one(Query::single_latest_per_key().key_exact(key))
        .await
        .ok()??;
    let bytes = blobs.get_bytes(entry.content_hash()).await.ok()?;
    String::from_utf8(bytes.to_vec()).ok()
}

async fn read_doc_string_key(
    state: &AppState,
    doc_id: &iroh_docs::NamespaceId,
    key: &str,
) -> Option<String> {
    read_meta(&state.docs, &state.blobs, doc_id, key).await
}

/// Fetch a map from relative file path to its true byte size as recorded in
/// the `meta:file:` document entries.
///
/// This is needed to correctly reconstruct 0-byte files on the reader side.
/// The watcher stores a 1-byte null sentinel (`\x00`) in the `file:` doc key
/// instead of an empty blob (iroh-docs rejects truly empty blobs).  The
/// `"size"` field in the companion `meta:file:` entry carries the truthful
/// file size, so the reader can write an empty file when size is 0.
///
/// # Known limitation
///
/// A genuine 1-byte file whose sole content byte is `\x00` appears identical
/// to a 0-byte sentinel at the wire level.  The `"size"` field disambiguates
/// on the reader side, so the file is still written correctly.  A future wire
/// format revision (e.g. a content-type flag or a length-prefix) could
/// eliminate the ambiguity entirely.
async fn fetch_meta_sizes(doc: &iroh_docs::api::Doc, blobs: &BlobsStore) -> HashMap<String, u64> {
    let mut sizes: HashMap<String, u64> = HashMap::new();
    let meta_query = Query::single_latest_per_key().key_prefix("meta:file:");
    let Ok(stream) = doc.get_many(meta_query).await else {
        return sizes;
    };
    tokio::pin!(stream);
    while let Some(Ok(entry)) = stream.next().await {
        let key = String::from_utf8_lossy(entry.key()).to_string();
        if let Some(rel) = key.strip_prefix("meta:file:")
            && !rel.is_empty()
            && let Ok(raw) = blobs.get_bytes(entry.content_hash()).await
            && let Ok(val) = serde_json::from_slice::<serde_json::Value>(&raw)
            && let Some(sz) = val["size"].as_u64()
        {
            sizes.insert(rel.to_owned(), sz);
        }
    }
    sizes
}

// ── Shared types ─────────────────────────────────────────────────────────────

#[derive(Serialize, ToSchema)]
pub struct Share {
    pub id: String,
    pub name: Option<String>,
    #[serde(rename = "createdAt")]
    pub created_at: Option<String>,
    #[serde(rename = "rootPath")]
    pub root_path: Option<String>,
    pub capability: String,
}

#[derive(Deserialize, ToSchema)]
struct ShareSyncProgressQuery {
    #[serde(rename = "shareId")]
    share_id: String,
}

#[derive(Serialize, ToSchema)]
struct ShareSyncProgressResponse {
    #[serde(rename = "shareId")]
    share_id: String,
    phase: String,
    #[serde(rename = "processedItems")]
    processed_items: u64,
    #[serde(rename = "totalItems")]
    total_items: Option<u64>,
    #[serde(rename = "updatedAt")]
    updated_at: String,
    message: String,
    #[serde(rename = "isError")]
    is_error: bool,
}

// ── Handler implementations ──────────────────────────────────────────────────

#[utoipa::path(
    get,
    path = "/api/sharesList",
    responses((status = 200, description = "List all shares", body = [Share]))
)]
async fn shares_list(State(state): State<Arc<AppState>>) -> Json<Vec<Share>> {
    let mut shares = Vec::new();

    if let Ok(mut stream) = state.docs.list().await {
        while let Some(Ok((doc_id, capability))) = stream.next().await {
            let name = read_doc_string_key(&state, &doc_id, "meta:name").await;
            let created_at = read_doc_string_key(&state, &doc_id, "meta:createdAt").await;
            let root_path = read_doc_string_key(&state, &doc_id, "meta:rootPath").await;

            let capability_str = match capability {
                iroh_docs::CapabilityKind::Write => "Write".to_string(),
                iroh_docs::CapabilityKind::Read => "Read".to_string(),
            };

            shares.push(Share {
                id: doc_id.to_string(),
                name,
                created_at,
                root_path,
                capability: capability_str,
            });
        }
    }

    Json(shares)
}

#[utoipa::path(
    get,
    path = "/api/shareSyncProgress",
    params(("shareId" = String, Query, description = "Share id to fetch sync progress for")),
    responses(
        (status = 200, description = "Sync progress for share", body = ShareSyncProgressResponse),
        (status = 404, description = "No sync progress found", body = ErrorResponse)
    )
)]
async fn share_sync_progress(
    State(state): State<Arc<AppState>>,
    axum::extract::Query(query): axum::extract::Query<ShareSyncProgressQuery>,
) -> Result<Json<ShareSyncProgressResponse>, (StatusCode, Json<serde_json::Value>)> {
    let progress = state
        .read_sync
        .get_progress(&query.share_id)
        .await
        .ok_or_else(|| {
            (
                StatusCode::NOT_FOUND,
                Json(serde_json::json!({ "error": "progress not found" })),
            )
        })?;

    Ok(Json(ShareSyncProgressResponse {
        share_id: progress.share_id,
        phase: progress.phase,
        processed_items: progress.processed_items,
        total_items: progress.total_items,
        updated_at: chrono::DateTime::<chrono::Utc>::from(progress.updated_at).to_rfc3339(),
        message: progress.message,
        is_error: progress.is_error,
    }))
}

#[derive(Deserialize, ToSchema)]
struct ShareCreateInput {
    name: String,
    #[serde(rename = "rootPath")]
    root_path: Option<String>,
}

#[utoipa::path(
    post,
    path = "/api/shareCreate",
    request_body = ShareCreateInput,
    responses(
        (status = 200, description = "Created share", body = Share),
        (status = 400, description = "Bad request", body = ErrorResponse)
    )
)]
async fn share_create(
    State(state): State<Arc<AppState>>,
    Json(input): Json<ShareCreateInput>,
) -> Result<Json<Share>, (StatusCode, Json<serde_json::Value>)> {
    if let Some(ref path) = input.root_path {
        validate_root_path(PathBuf::from(path).as_path(), RootPathPurpose::ShareSource).map_err(
            |err| {
                (
                    StatusCode::BAD_REQUEST,
                    Json(serde_json::json!({ "error": format!("invalid rootPath: {err}") })),
                )
            },
        )?;
    }

    let doc = state.docs.create().await.unwrap();
    let author_id = state.docs.author_default().await.unwrap();
    let created_at = chrono::Utc::now().to_rfc3339();

    doc.set_bytes(author_id, "meta:name", input.name.as_bytes().to_vec())
        .await
        .unwrap();
    doc.set_bytes(author_id, "meta:createdAt", created_at.as_bytes().to_vec())
        .await
        .unwrap();

    if let Some(ref path) = input.root_path {
        doc.set_bytes(author_id, "meta:rootPath", path.as_bytes().to_vec())
            .await
            .unwrap();
        if let Err(e) = state
            .watchers
            .start_watcher(doc.id(), PathBuf::from(path))
            .await
        {
            eprintln!("[shareCreate] Failed to start watcher: {}", e);
        }
    }

    let created = Share {
        id: doc.id().to_string(),
        name: Some(input.name),
        created_at: Some(created_at),
        root_path: input.root_path,
        capability: "Write".to_string(),
    };

    state
        .record_activity(
            ActivityEventKind::ShareCreated,
            format!("Created share {}", created.id),
            Some(created.id.clone()),
            None,
            None,
        )
        .await;

    Ok(Json(created))
}

#[derive(Deserialize, ToSchema)]
struct ShareTicketInput {
    #[serde(rename = "docId")]
    doc_id: String,
    mode: String,
    #[serde(rename = "expiresAt")]
    expires_at: Option<String>,
}

#[utoipa::path(
    post,
    path = "/api/shareTicket",
    request_body = ShareTicketInput,
    responses(
        (status = 200, description = "Generated share ticket", body = TicketResponse),
        (status = 400, description = "Bad request", body = ErrorResponse),
        (status = 500, description = "Failed to generate ticket", body = ErrorResponse)
    )
)]
async fn share_ticket(
    State(state): State<Arc<AppState>>,
    Json(input): Json<ShareTicketInput>,
) -> Result<Json<TicketResponse>, (StatusCode, Json<serde_json::Value>)> {
    use std::str::FromStr;
    let doc_id = iroh_docs::NamespaceId::from_str(&input.doc_id).map_err(|_| {
        (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": "invalid share id" })),
        )
    })?;

    let doc = state.docs.open(doc_id).await.map_err(|e| {
        eprintln!("[shareTicket] Failed to open doc: {}", e);
        (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": "share not found" })),
        )
    })?;
    let doc = doc.ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": "share not found" })),
        )
    })?;

    let mode = match input.mode.as_str() {
        "Write" => iroh_docs::api::protocol::ShareMode::Write,
        _ => iroh_docs::api::protocol::ShareMode::Read,
    };

    let ticket = doc
        .share(
            mode,
            iroh_docs::api::protocol::AddrInfoOptions::RelayAndAddresses,
        )
        .await
        .map_err(|e| {
            eprintln!("[shareTicket] Failed to generate ticket: {}", e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "error": "failed to generate ticket" })),
            )
        })?;

    let ticket_id = next_ticket_id(&state);
    let created_at = chrono::Utc::now().to_rfc3339();
    let ticket_str = ticket.to_string();

    {
        let mut store = state.ticket_store.lock().await;
        store.expire_due_and_cleanup();
        store.issued.insert(
            0,
            IssuedTicketRecord {
                id: ticket_id.clone(),
                share_id: input.doc_id.clone(),
                mode: input.mode.clone(),
                ticket: ticket_str.clone(),
                status: TicketStatus::Pending,
                created_at: created_at.clone(),
                expires_at: input.expires_at.clone(),
                one_time: true,
            },
        );
    }

    let response = TicketResponse {
        id: ticket_id,
        ticket: ticket_str,
        status: TicketStatus::Pending,
        created_at,
        expires_at: input.expires_at,
        one_time: true,
    };

    state
        .record_activity(
            ActivityEventKind::TicketIssued,
            format!("Issued {} ticket for share {}", input.mode, input.doc_id),
            Some(input.doc_id),
            None,
            Some(response.id.clone()),
        )
        .await;

    Ok(Json(response))
}

#[derive(Deserialize, ToSchema)]
struct ShareJoinInput {
    ticket: String,
    #[serde(rename = "rootPath")]
    root_path: Option<String>,
}

#[derive(Deserialize, ToSchema)]
struct ValidatePathInput {
    purpose: String,
    #[serde(rename = "rootPath")]
    root_path: String,
}

#[derive(Serialize, ToSchema)]
struct ValidatePathResponse {
    valid: bool,
    reason: Option<String>,
}

#[derive(Deserialize, ToSchema)]
struct ShareRemoveInput {
    #[serde(rename = "shareId")]
    share_id: String,
}

#[utoipa::path(
    post,
    path = "/api/shareJoin",
    request_body = ShareJoinInput,
    responses(
        (status = 200, description = "Joined share", body = Share),
        (status = 400, description = "Bad request", body = ErrorResponse),
        (status = 408, description = "Join timed out", body = ErrorResponse)
    )
)]
async fn share_join(
    State(state): State<Arc<AppState>>,
    Json(input): Json<ShareJoinInput>,
) -> Result<Json<Share>, (StatusCode, Json<serde_json::Value>)> {
    use std::str::FromStr;
    let raw_ticket = input.ticket.clone();

    let consumed_local_ticket_id = {
        let mut store = state.ticket_store.lock().await;
        store.expire_due_and_cleanup();
        if let Some(record) = store.issued.iter_mut().find(|t| t.ticket == raw_ticket) {
            if record.status != TicketStatus::Pending {
                return Err((
                    StatusCode::BAD_REQUEST,
                    Json(serde_json::json!({ "error": "ticket unavailable" })),
                ));
            }
            record.status = TicketStatus::Claimed;
            Some(record.id.clone())
        } else {
            None
        }
    };

    let ticket = iroh_docs::DocTicket::from_str(&input.ticket).map_err(|_| {
        (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": "invalid ticket" })),
        )
    })?;

    if ticket.nodes.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": "ticket contains no nodes" })),
        ));
    }

    let ticket_nodes = ticket.nodes.clone();

    let capability = match ticket.capability {
        iroh_docs::Capability::Write(_) => "Write",
        iroh_docs::Capability::Read(_) => "Read",
    };

    for node_addr in &ticket.nodes {
        state.auth.allow(node_addr.id);
    }
    if let Err(err) = state
        .trusted_peers
        .remember_many(ticket.nodes.iter().map(|n| n.id))
        .await
    {
        eprintln!("[shareJoin] Failed to persist trusted peers: {}", err);
    }

    let ticket_peer_ids: Vec<iroh::EndpointId> = ticket.nodes.iter().map(|n| n.id).collect();

    let doc = tokio::time::timeout(SHARE_JOIN_IMPORT_TIMEOUT, state.docs.import(ticket))
        .await
        .map_err(|_| {
            (
                StatusCode::REQUEST_TIMEOUT,
                Json(serde_json::json!({
                    "error": "share join timed out"
                })),
            )
        })?
        .map_err(|e| {
            eprintln!("[shareJoin] Failed to import ticket: {}", e);
            (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({ "error": "failed to import ticket" })),
            )
        })?;

    if let Err(err) = doc.start_sync(ticket_nodes).await {
        eprintln!("[shareJoin] Failed to start doc sync: {}", err);
    }

    // Record granted capability for every node listed in the accepted ticket.
    // This avoids trusting caller-supplied peer identity in the HTTP payload.
    let cap = if capability == "Write" {
        permissions::Capability::Write
    } else {
        permissions::Capability::Read
    };
    state
        .permissions
        .grant_many(ticket_peer_ids, doc.id(), cap)
        .await;

    let root_path = if capability == "Write" {
        read_doc_string_key(&state, &doc.id(), "meta:rootPath").await
    } else {
        input.root_path.clone()
    };

    if let Some(ref path) = root_path {
        let purpose = if capability == "Write" {
            RootPathPurpose::ShareSource
        } else {
            RootPathPurpose::DownloadTarget
        };
        validate_root_path(PathBuf::from(path).as_path(), purpose).map_err(|err| {
            (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({ "error": format!("invalid rootPath: {err}") })),
            )
        })?;
    }

    if let Some(ref path) = root_path {
        if capability == "Write" {
            if let Err(e) = state
                .watchers
                .start_watcher(doc.id(), PathBuf::from(path))
                .await
            {
                eprintln!("[shareJoin] Failed to start watcher: {}", e);
            }
        } else {
            if let Err(err) = state
                .mirror_state
                .upsert_read_mirror_root(&doc.id().to_string(), path)
                .await
            {
                eprintln!("[shareJoin] Failed to persist read mirror root: {}", err);
            }

            // Kick off the background sync loop immediately; the first iteration
            // runs right away so progress is visible without blocking this HTTP response.
            start_read_sync_background(state.clone(), doc.id(), PathBuf::from(path)).await;
        }
    }

    let joined_id;
    {
        let mut store = state.ticket_store.lock().await;
        joined_id = next_ticket_id(&state);
        store.joined.insert(
            0,
            JoinedTicketRecord {
                id: joined_id.clone(),
                share_id: doc.id().to_string(),
                ticket: raw_ticket,
                joined_at: chrono::Utc::now().to_rfc3339(),
                root_path: root_path.clone(),
                issued_ticket_id: consumed_local_ticket_id,
            },
        );
    }

    state
        .record_activity(
            ActivityEventKind::ShareJoined,
            format!("Joined share {}", doc.id()),
            Some(doc.id().to_string()),
            None,
            Some(joined_id),
        )
        .await;

    Ok(Json(Share {
        id: doc.id().to_string(),
        name: None,
        created_at: None,
        root_path,
        capability: capability.to_string(),
    }))
}

#[utoipa::path(
    post,
    path = "/api/validatePath",
    request_body = ValidatePathInput,
    responses(
        (status = 200, description = "Path validation result", body = ValidatePathResponse),
        (status = 400, description = "Bad request", body = ErrorResponse)
    )
)]
async fn validate_path(
    Json(input): Json<ValidatePathInput>,
) -> Result<Json<ValidatePathResponse>, (StatusCode, Json<serde_json::Value>)> {
    let purpose = match input.purpose.as_str() {
        "source" => RootPathPurpose::ShareSource,
        "target" => RootPathPurpose::DownloadTarget,
        _ => {
            return Ok(Json(ValidatePathResponse {
                valid: false,
                reason: Some("Invalid purpose".to_string()),
            }));
        }
    };

    match validate_root_path(PathBuf::from(&input.root_path).as_path(), purpose) {
        Ok(_) => Ok(Json(ValidatePathResponse {
            valid: true,
            reason: None,
        })),
        Err(err) => Ok(Json(ValidatePathResponse {
            valid: false,
            reason: Some(err.to_string()),
        })),
    }
}

#[utoipa::path(
    post,
    path = "/api/shareRemove",
    request_body = ShareRemoveInput,
    responses(
        (status = 200, description = "Share removed successfully", body = serde_json::Value),
        (status = 404, description = "Share not found", body = ErrorResponse)
    )
)]
async fn share_remove(
    State(state): State<Arc<AppState>>,
    Json(input): Json<ShareRemoveInput>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    use std::str::FromStr;

    // Parse the share ID as a namespace ID
    let share_id = iroh_docs::NamespaceId::from_str(&input.share_id).map_err(|_| {
        (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": "invalid share id" })),
        )
    })?;

    // Verify the share exists by trying to open it
    let _doc = state
        .docs
        .open(share_id)
        .await
        .map_err(|e| {
            eprintln!("[shareRemove] Failed to open doc: {}", e);
            (
                StatusCode::NOT_FOUND,
                Json(serde_json::json!({ "error": "share not found" })),
            )
        })?
        .ok_or_else(|| {
            (
                StatusCode::NOT_FOUND,
                Json(serde_json::json!({ "error": "share not found" })),
            )
        })?;

    // Revoke all issued tickets for this share
    {
        let mut store = state.ticket_store.lock().await;
        store.expire_due_and_cleanup();
        for ticket in &mut store.issued {
            if ticket.share_id == input.share_id && ticket.status == TicketStatus::Pending {
                ticket.status = TicketStatus::Revoked;
            }
        }
    }

    // Stop the watcher for this share
    state.watchers.stop_watcher(&share_id).await;

    // Record activity event
    state
        .record_activity(
            ActivityEventKind::ShareRemoved,
            format!("Removed share {}", input.share_id),
            Some(input.share_id),
            None,
            None,
        )
        .await;

    Ok(Json(serde_json::json!({})))
}

async fn sync_read_mirror_once(
    state: &AppState,
    doc_id: iroh_docs::NamespaceId,
    root_path: PathBuf,
) -> anyhow::Result<()> {
    let share_id = doc_id.to_string();
    tokio::fs::create_dir_all(&root_path).await?;

    // Discover existing untracked local files and mark them as local extras so
    // incoming shared paths can detect collisions correctly.
    state
        .read_sync
        .set_progress(
            &share_id,
            "discovering-local-state",
            0,
            None,
            "Scanning local directory for pre-existing files".to_string(),
        )
        .await;
    for entry in walkdir::WalkDir::new(&root_path)
        .follow_links(false)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        if !entry.file_type().is_file() {
            continue;
        }
        let rel_path = match entry.path().strip_prefix(&root_path) {
            Ok(p) => p.to_string_lossy().replace('\\', "/"),
            Err(_) => continue,
        };
        if rel_path.is_empty() {
            continue;
        }
        if state
            .mirror_state
            .get_entry(&share_id, &rel_path)
            .await?
            .is_none()
        {
            state
                .mirror_state
                .upsert_entry(&share_id, &rel_path, PathKind::LocalExtra, None, None)
                .await?;
        }
    }

    let doc = state
        .docs
        .open(doc_id)
        .await?
        .ok_or_else(|| anyhow::anyhow!("doc not found: {}", doc_id))?;

    let mut incoming_manifest = Vec::new();
    state
        .read_sync
        .set_progress(
            &share_id,
            "fetching-manifest",
            0,
            None,
            "Reading shared manifest from document".to_string(),
        )
        .await;
    for attempt in 0..50u8 {
        incoming_manifest.clear();
        let query = Query::single_latest_per_key().key_prefix("file:");
        let stream = match tokio::time::timeout(Duration::from_secs(2), doc.get_many(query)).await {
            Ok(Ok(stream)) => stream,
            Ok(Err(err)) => return Err(err),
            Err(_) => {
                if attempt == 49 {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(200)).await;
                continue;
            }
        };
        tokio::pin!(stream);
        let deadline = tokio::time::Instant::now() + Duration::from_secs(2);

        loop {
            let now = tokio::time::Instant::now();
            if now >= deadline {
                break;
            }
            let next_item = tokio::time::timeout(deadline - now, stream.next()).await;
            let maybe = match next_item {
                Ok(value) => value,
                Err(_) => break,
            };
            let Some(entry) = maybe else {
                break;
            };
            let entry = entry?;
            let key = String::from_utf8_lossy(entry.key()).to_string();
            if !key.starts_with("file:") {
                continue;
            }
            let rel_path = key[5..].to_string();
            if rel_path.is_empty() {
                continue;
            }
            incoming_manifest.push(IncomingManifestEntry {
                relative_path: rel_path,
                content_hash: entry.content_hash().to_string(),
                last_seen_revision: entry.timestamp().to_string(),
            });
        }

        if !incoming_manifest.is_empty() || attempt == 49 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }

    incoming_manifest.sort_unstable_by(|a, b| a.relative_path.cmp(&b.relative_path));

    let tracked_cursor = state
        .mirror_state
        .mirrored_entries_cursor(&share_id, 2048)?;
    let local_extras: std::collections::HashSet<String> = state
        .mirror_state
        .list_local_extra_paths(&share_id)
        .await?
        .into_iter()
        .collect();

    let plan = reconciler::plan_reconciliation_from_cursor_with_config(
        share_id.clone(),
        tracked_cursor,
        incoming_manifest.into_iter(),
        local_extras,
        ReconcilerConfig::default(),
    )?;

    // Build a map of true file sizes from meta:file: entries.  This is used
    // to detect 0-byte files, which the watcher encodes with a 1-byte null
    // sentinel blob; see `fetch_meta_sizes` and `ingest_file` in fs/watcher.rs
    // for the full encoding contract and its known limitation.
    let meta_sizes = fetch_meta_sizes(&doc, &state.blobs).await;

    state
        .read_sync
        .set_progress(
            &share_id,
            "applying-plan",
            0,
            Some(plan.actions.len() as u64),
            format!(
                "Applying {} planned filesystem operations",
                plan.actions.len()
            ),
        )
        .await;

    let mut apply_batch = Vec::with_capacity(plan.actions.len());
    for action in plan.actions {
        // Extract the target relative path for this action so we can consult meta_sizes.
        let action_rel: Option<&str> = match &action {
            reconciler::ReconciliationAction::Create { relative_path, .. } => {
                Some(relative_path.as_str())
            }
            reconciler::ReconciliationAction::Update { relative_path, .. } => {
                Some(relative_path.as_str())
            }
            reconciler::ReconciliationAction::Rename { to_path, .. } => Some(to_path.as_str()),
            reconciler::ReconciliationAction::Delete { .. } => None,
        };

        let bytes = match &action {
            reconciler::ReconciliationAction::Create { content_hash, .. }
            | reconciler::ReconciliationAction::Update {
                new_content_hash: content_hash,
                ..
            }
            | reconciler::ReconciliationAction::Rename { content_hash, .. } => {
                // If meta records size 0, the owner stored a 1-byte null sentinel;
                // produce an empty byte slice so the reader writes a 0-byte file.
                if action_rel.and_then(|r| meta_sizes.get(r)).copied() == Some(0) {
                    Some(Bytes::new())
                } else {
                    let hash = iroh_blobs::Hash::from_str(content_hash)?;
                    Some(state.blobs.get_bytes(hash).await?)
                }
            }
            reconciler::ReconciliationAction::Delete { .. } => None,
        };
        apply_batch.push(FsApplyWork { action, bytes });
    }

    let apply_results = tokio::task::spawn_blocking({
        let root_path = root_path.clone();
        move || sync::apply_batch(&root_path, apply_batch)
    })
    .await?;

    // Now process all results asynchronously (DB updates)
    let mut processed: u64 = 0;
    let mut throttle = sync::ReadSyncManager::progress_throttle();

    for result in apply_results {
        match result.kind {
            FsApplyResultKind::Success {
                path_kind,
                content_hash,
                last_seen_revision,
            } => {
                if let Some(hash) = content_hash
                    && let Some(rev) = last_seen_revision
                {
                    state
                        .mirror_state
                        .upsert_entry(
                            &share_id,
                            &result.relative_path,
                            path_kind,
                            Some(&hash),
                            Some(&rev),
                        )
                        .await?;
                }
            }
            FsApplyResultKind::DeleteSuccess => {
                state
                    .mirror_state
                    .delete_entry(&share_id, &result.relative_path)
                    .await?;
            }
            FsApplyResultKind::Error { message } => {
                state
                    .mirror_state
                    .record_conflict(
                        &share_id,
                        &result.relative_path,
                        mirror_state::ConflictKind::FileSystemApplyError,
                        &message,
                    )
                    .await?;
            }
        }

        processed += 1;
        if throttle.should_emit() {
            state
                .read_sync
                .set_progress(
                    &share_id,
                    "applying-plan",
                    processed,
                    None,
                    "Applying mirror updates".to_string(),
                )
                .await;
        }
    }

    for conflict in plan.new_conflicts {
        state
            .mirror_state
            .record_conflict(
                &share_id,
                &conflict.relative_path,
                conflict.kind,
                &conflict.details,
            )
            .await?;
    }

    state
        .read_sync
        .set_progress(
            &share_id,
            "completed",
            processed,
            None,
            "Mirror sync completed".to_string(),
        )
        .await;

    Ok(())
}

async fn start_read_sync_background(
    state: Arc<AppState>,
    doc_id: iroh_docs::NamespaceId,
    root_path: PathBuf,
) {
    let share_id = doc_id.to_string();
    state
        .read_sync
        .set_progress(
            &share_id,
            "queued",
            0,
            None,
            "Read mirror sync queued".to_string(),
        )
        .await;

    let task_state = state.clone();
    state
        .read_sync
        .start_or_replace(doc_id, async move {
            let mut ticker = sync::ReadSyncManager::sync_interval();
            loop {
                ticker.tick().await;
                if let Err(err) =
                    sync_read_mirror_once(&task_state, doc_id, root_path.clone()).await
                {
                    task_state
                        .read_sync
                        .set_error(&share_id, format!("sync failed: {}", err))
                        .await;
                }
            }
        })
        .await;
}
