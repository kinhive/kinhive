pub mod activity;
pub mod auth;
pub mod entitlement_claim;
pub mod entitlement_store;
pub mod fs;
pub mod mirror_state;
pub mod peer_api;
pub mod peer_grant_store;
pub mod reconciler;
pub mod sync;
pub mod ticket_policy;
pub mod ticket_store;
pub mod trusted_peers;

use std::{
    collections::HashMap,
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
use entitlement_store::StoredEntitlement;
use fs::{
    MountDescriptor, RootPathPurpose, WatcherManager, load_mount_descriptors, validate_root_path,
};
use mirror_state::{MirrorStateStore, PathKind};
use peer_api::{
    PeerGrantResponse, PeerGrantUpdateInput, PeerRevokeInput, PeerRevokeResponse,
    PeerSessionResponse, PeerShareRevokeInput, ShareCapability, SharePeerResponse,
    peer_grant_update, peer_revoke, peer_share_revoke, peers_list, share_peers,
};
use reconciler::{IncomingManifestEntry, ReconcilerConfig};
use sync::{FsApplyResultKind, FsApplyWork, ReadSyncManager};
use ticket_policy::{
    TicketConstraint, TicketConstraints, TicketPolicyEngine, TicketStatus,
    constraints_display_label, default_constraints,
};
use ticket_store::{SqliteTicketStore, StoredIssuedTicket, StoredJoinedTicket};

const SHARE_JOIN_IMPORT_TIMEOUT: Duration = Duration::from_secs(10);

// ── API response types ───────────────────────────────────────────────────────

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
    #[serde(rename = "useCount")]
    use_count: u64,
    constraints: TicketConstraints,
    #[serde(rename = "constraintsLabel")]
    constraints_label: String,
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

impl From<StoredIssuedTicket> for IssuedTicketRecord {
    fn from(t: StoredIssuedTicket) -> Self {
        let label = constraints_display_label(&t.constraints);
        Self {
            id: t.id,
            share_id: t.share_id,
            mode: t.mode,
            ticket: t.ticket,
            status: t.status,
            created_at: t.created_at,
            expires_at: t.expires_at,
            use_count: t.use_count,
            constraints: t.constraints,
            constraints_label: label,
        }
    }
}

impl From<StoredJoinedTicket> for JoinedTicketRecord {
    fn from(t: StoredJoinedTicket) -> Self {
        Self {
            id: t.id,
            share_id: t.share_id,
            ticket: t.ticket,
            joined_at: t.joined_at,
            root_path: t.root_path,
            issued_ticket_id: t.issued_ticket_id,
        }
    }
}

#[derive(Serialize, Clone, ToSchema)]
struct EntitlementRecord {
    #[serde(rename = "entitlementId")]
    entitlement_id: String,
    #[serde(rename = "issuedTicketId")]
    issued_ticket_id: String,
    #[serde(rename = "granteeNodeId")]
    grantee_node_id: Option<String>,
    status: TicketStatus,
    #[serde(rename = "maxUses")]
    max_uses: u64,
    #[serde(rename = "useCount")]
    use_count: u64,
    #[serde(rename = "expiresAt")]
    expires_at: Option<String>,
    #[serde(rename = "createdAt")]
    created_at: String,
}

impl From<StoredEntitlement> for EntitlementRecord {
    fn from(e: StoredEntitlement) -> Self {
        Self {
            entitlement_id: e.entitlement_id,
            issued_ticket_id: e.issued_ticket_id,
            grantee_node_id: e.grantee_node_id,
            status: e.status,
            max_uses: e.max_uses,
            use_count: e.use_count,
            expires_at: e.expires_at,
            created_at: e.created_at,
        }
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
    pub ticket_store: Arc<SqliteTicketStore>,
    pub policy_engine: Arc<TicketPolicyEngine>,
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
        peer_api::peer_grant_update,
        peer_api::peer_share_revoke,
        shares_list,
        issued_tickets_list,
        joined_tickets_list,
        ticket_revoke,
        ticket_update_constraints,
        entitlements_list,
        entitlement_revoke,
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
        ShareTicketInput,
        ShareJoinInput,
        ShareRemoveInput,
        ShareSyncProgressResponse,
        TicketResponse,
        TicketConstraint,
        TicketStatus,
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

    let read_sync = Arc::new(ReadSyncManager::new());

    let ticket_store = Arc::new(SqliteTicketStore::load(data_dir.join("tickets.sqlite3")).await?);
    let policy_engine = Arc::new(TicketPolicyEngine::new().map_err(|e| anyhow::anyhow!(e))?);
    let ticket_seq_start = ticket_store.next_seq().await.unwrap_or(1);

    // Attach grant store for defence-in-depth checking in Strict mode.
    // Setting unconditionally is safe: Open mode never consults the store.
    auth_hook.set_grant_store(ticket_store.clone());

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
    let entitlement_handler = Arc::new(entitlement_claim::EntitlementClaimHandler::new(
        ticket_store.clone(),
        auth_hook.clone(),
    ));
    let iroh_router = IrohRouter::builder(endpoint.clone())
        .accept(BLOBS_ALPN, Arc::new(BlobsProtocol::new(&blobs_store, None)))
        .accept(GOSSIP_ALPN, Arc::new(gossip.clone()))
        .accept(DOCS_ALPN, Arc::new(docs.clone()))
        .accept(
            entitlement_claim::ENTITLEMENT_CLAIM_ALPN,
            entitlement_handler,
        )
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
        ticket_store,
        policy_engine,
        activity_store: Arc::new(tokio::sync::Mutex::new(ActivityStore::default())),
        ticket_seq: Arc::new(AtomicU64::new(ticket_seq_start)),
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
    #[serde(rename = "useCount")]
    use_count: u64,
    constraints: TicketConstraints,
    #[serde(rename = "constraintsLabel")]
    constraints_label: String,
    entitlements: Vec<EntitlementRecord>,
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
    Json(openapi_json_value())
}

pub fn openapi_json_value() -> serde_json::Value {
    let mut value =
        serde_json::to_value(ApiDoc::openapi()).unwrap_or_else(|_| serde_json::json!({}));
    if let Some(obj) = value.as_object_mut() {
        obj.entry("$schema".to_string()).or_insert_with(|| {
            serde_json::Value::String(
                "https://spec.openapis.org/oas/3.1/schema/2022-10-07".to_string(),
            )
        });
    }
    value
}

pub fn openapi_json_pretty() -> anyhow::Result<String> {
    Ok(serde_json::to_string_pretty(&openapi_json_value())?)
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
async fn issued_tickets_list(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<IssuedTicketRecord>>, (StatusCode, Json<serde_json::Value>)> {
    let tickets = state.ticket_store.list_issued().await.map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": format!("failed to list tickets: {e}") })),
        )
    })?;
    Ok(Json(
        tickets.into_iter().map(IssuedTicketRecord::from).collect(),
    ))
}

#[utoipa::path(
    get,
    path = "/api/tickets/joined",
    responses((status = 200, description = "List joined tickets", body = [JoinedTicketRecord]))
)]
async fn joined_tickets_list(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<JoinedTicketRecord>>, (StatusCode, Json<serde_json::Value>)> {
    let tickets = state.ticket_store.list_joined().await.map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": format!("failed to list tickets: {e}") })),
        )
    })?;
    Ok(Json(
        tickets.into_iter().map(JoinedTicketRecord::from).collect(),
    ))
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
    let ticket = state
        .ticket_store
        .get_issued_by_id(&input.id)
        .await
        .map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "error": format!("store error: {e}") })),
            )
        })?
        .ok_or_else(|| {
            (
                StatusCode::NOT_FOUND,
                Json(serde_json::json!({ "error": "ticket not found" })),
            )
        })?;

    if ticket.status == TicketStatus::Pending {
        // Generate Cedar forbid policy and persist revocation
        let forbid_policy =
            TicketPolicyEngine::generate_forbid_policy(&ticket.id, &ticket.share_id);
        let new_cedar = if let Some(existing) = &ticket.cedar_policy {
            format!("{existing}\n{forbid_policy}")
        } else {
            forbid_policy
        };
        state
            .ticket_store
            .update_status(&input.id, &TicketStatus::Revoked)
            .await
            .map_err(|e| {
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(serde_json::json!({ "error": format!("store error: {e}") })),
                )
            })?;
        state
            .ticket_store
            .update_cedar_policy(&input.id, &new_cedar)
            .await
            .ok();

        state
            .record_activity(
                ActivityEventKind::TicketRevoked,
                format!("Revoked ticket {}", input.id),
                Some(ticket.share_id.clone()),
                None,
                Some(input.id.clone()),
            )
            .await;

        // Cascade: revoke all pending entitlements for this ticket.
        state
            .ticket_store
            .revoke_all_entitlements_for_ticket(&input.id)
            .await
            .ok();
    }

    // Re-read to return updated state
    let updated = state
        .ticket_store
        .get_issued_by_id(&input.id)
        .await
        .map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "error": format!("store error: {e}") })),
            )
        })?
        .ok_or_else(|| {
            (
                StatusCode::NOT_FOUND,
                Json(serde_json::json!({ "error": "ticket not found" })),
            )
        })?;

    Ok(Json(IssuedTicketRecord::from(updated)))
}

#[derive(Deserialize, ToSchema)]
struct TicketConstraintUpdateInput {
    id: String,
    constraints: TicketConstraints,
}

#[utoipa::path(
    post,
    path = "/api/tickets/constraints",
    request_body = TicketConstraintUpdateInput,
    responses(
        (status = 200, description = "Updated ticket", body = IssuedTicketRecord),
        (status = 400, description = "Ticket not pending", body = ErrorResponse),
        (status = 404, description = "Ticket not found", body = ErrorResponse)
    )
)]
async fn ticket_update_constraints(
    State(state): State<Arc<AppState>>,
    Json(input): Json<TicketConstraintUpdateInput>,
) -> Result<Json<IssuedTicketRecord>, (StatusCode, Json<serde_json::Value>)> {
    let ticket = state
        .ticket_store
        .get_issued_by_id(&input.id)
        .await
        .map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "error": format!("store error: {e}") })),
            )
        })?
        .ok_or_else(|| {
            (
                StatusCode::NOT_FOUND,
                Json(serde_json::json!({ "error": "ticket not found" })),
            )
        })?;

    if ticket.status != TicketStatus::Pending {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": "can only update pending tickets" })),
        ));
    }

    // Regenerate Cedar policy with new constraints
    let created_ts = chrono::DateTime::parse_from_rfc3339(&ticket.created_at)
        .map(|dt| dt.timestamp())
        .unwrap_or(0);
    let new_cedar = TicketPolicyEngine::generate_permit_policy(
        &ticket.id,
        &ticket.share_id,
        &input.constraints,
        created_ts,
    );

    let updated = state
        .ticket_store
        .update_constraints(&input.id, &input.constraints, Some(&new_cedar))
        .await
        .map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "error": format!("store error: {e}") })),
            )
        })?
        .ok_or_else(|| {
            (
                StatusCode::NOT_FOUND,
                Json(serde_json::json!({ "error": "ticket not found after update" })),
            )
        })?;

    Ok(Json(IssuedTicketRecord::from(updated)))
}

// ── Entitlement endpoints ────────────────────────────────────────────────────

#[derive(Deserialize, ToSchema)]
struct EntitlementRevokeInput {
    #[serde(rename = "entitlementId")]
    entitlement_id: String,
}

#[utoipa::path(
    post,
    path = "/api/entitlements/revoke",
    request_body = EntitlementRevokeInput,
    responses(
        (status = 200, description = "Revoked entitlement", body = EntitlementRecord),
        (status = 404, description = "Entitlement not found", body = ErrorResponse)
    )
)]
async fn entitlement_revoke(
    State(state): State<Arc<AppState>>,
    Json(input): Json<EntitlementRevokeInput>,
) -> Result<Json<EntitlementRecord>, (StatusCode, Json<serde_json::Value>)> {
    state
        .ticket_store
        .revoke_entitlement(&input.entitlement_id)
        .await
        .map_err(|e| {
            let msg = e.to_string();
            if msg.contains("not found") {
                (
                    StatusCode::NOT_FOUND,
                    Json(serde_json::json!({ "error": "entitlement not found" })),
                )
            } else {
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(serde_json::json!({ "error": format!("store error: {e}") })),
                )
            }
        })?;

    let updated = state
        .ticket_store
        .get_entitlement_by_id(&input.entitlement_id)
        .await
        .map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "error": format!("store error: {e}") })),
            )
        })?
        .ok_or_else(|| {
            (
                StatusCode::NOT_FOUND,
                Json(serde_json::json!({ "error": "entitlement not found" })),
            )
        })?;

    Ok(Json(EntitlementRecord::from(updated)))
}

#[derive(Deserialize, ToSchema)]
struct EntitlementListQuery {
    #[serde(rename = "ticketId")]
    ticket_id: String,
}

#[utoipa::path(
    get,
    path = "/api/entitlements",
    params(("ticketId" = String, Query, description = "Ticket ID to list entitlements for")),
    responses(
        (status = 200, description = "Entitlements for ticket", body = [EntitlementRecord]),
        (status = 500, description = "Store error", body = ErrorResponse)
    )
)]
async fn entitlements_list(
    State(state): State<Arc<AppState>>,
    axum::extract::Query(query): axum::extract::Query<EntitlementListQuery>,
) -> Result<Json<Vec<EntitlementRecord>>, (StatusCode, Json<serde_json::Value>)> {
    // Expire due entitlements before listing
    state.ticket_store.expire_due_entitlements().await.ok();

    let ents = state
        .ticket_store
        .list_entitlements_for_ticket(&query.ticket_id)
        .await
        .map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "error": format!("store error: {e}") })),
            )
        })?;

    Ok(Json(
        ents.into_iter().map(EntitlementRecord::from).collect(),
    ))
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
    constraints: Option<TicketConstraints>,
    /// Number of entitlements to create (default 1).
    #[serde(rename = "entitlementCount", default = "default_entitlement_count")]
    entitlement_count: u32,
}

fn default_entitlement_count() -> u32 {
    1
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
    let constraints = input.constraints.unwrap_or_else(default_constraints);

    // Generate Cedar policy from constraints
    let created_ts = chrono::DateTime::parse_from_rfc3339(&created_at)
        .map(|dt| dt.timestamp())
        .unwrap_or(0);
    let cedar_policy = TicketPolicyEngine::generate_permit_policy(
        &ticket_id,
        &input.doc_id,
        &constraints,
        created_ts,
    );
    let constraints_label = constraints_display_label(&constraints);

    let stored = StoredIssuedTicket {
        id: ticket_id.clone(),
        share_id: input.doc_id.clone(),
        mode: input.mode.clone(),
        ticket: ticket_str.clone(),
        status: TicketStatus::Pending,
        created_at: created_at.clone(),
        expires_at: input.expires_at.clone(),
        use_count: 0,
        constraints: constraints.clone(),
        cedar_policy: Some(cedar_policy),
    };

    state
        .ticket_store
        .insert_issued(&stored)
        .await
        .map_err(|e| {
            // Detect unique-constraint violation on the ticket column — iroh can
            // return identical ticket strings for the same doc+node combination.
            if e.to_string()
                .contains("UNIQUE constraint failed: issued_tickets.ticket")
            {
                return (
                    StatusCode::CONFLICT,
                    Json(
                        serde_json::json!({ "error": "ticket token already issued; please retry" }),
                    ),
                );
            }
            eprintln!("[shareTicket] Failed to persist ticket: {}", e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "error": "failed to store ticket" })),
            )
        })?;

    // Create entitlement records for this ticket.
    let count = input.entitlement_count.max(1);
    let mut entitlement_records: Vec<EntitlementRecord> = Vec::with_capacity(count as usize);
    for _ in 0..count {
        let ent_id = uuid::Uuid::new_v4().to_string();
        let ent_cedar = TicketPolicyEngine::generate_entitlement_permit_policy(
            &ent_id,
            &input.doc_id,
            &constraints,
            created_ts,
        );
        let ent = StoredEntitlement {
            entitlement_id: ent_id,
            issued_ticket_id: ticket_id.clone(),
            grantee_node_id: None,
            status: TicketStatus::Pending,
            max_uses: constraints
                .iter()
                .find_map(|c| match c {
                    TicketConstraint::MaxUses { max } => Some(*max),
                    #[allow(unreachable_patterns)]
                    _ => None,
                })
                .unwrap_or(1),
            use_count: 0,
            expires_at: input.expires_at.clone(),
            created_at: created_at.clone(),
            cedar_policy: Some(ent_cedar),
        };
        state
            .ticket_store
            .insert_entitlement(&ent)
            .await
            .map_err(|e| {
                eprintln!("[shareTicket] Failed to create entitlement: {}", e);
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(serde_json::json!({ "error": "failed to create entitlement" })),
                )
            })?;
        entitlement_records.push(EntitlementRecord::from(ent));
    }

    let response = TicketResponse {
        id: ticket_id,
        ticket: ticket_str,
        status: TicketStatus::Pending,
        created_at,
        expires_at: input.expires_at,
        use_count: 0,
        constraints,
        constraints_label,
        entitlements: entitlement_records,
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
    /// Entitlement ID to claim during join. Required when joining a
    /// locally-issued ticket; ignored for foreign tickets.
    #[serde(rename = "entitlementId")]
    entitlement_id: String,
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

    // Look up the ticket locally and evaluate Cedar policy if issued locally.
    // We only consume (bind consumer/increment use count/mark claimed) after successful join.
    let consumed_local_ticket = {
        let local_record = state
            .ticket_store
            .get_issued_by_ticket_string(&raw_ticket)
            .await
            .ok()
            .flatten();

        if let Some(record) = local_record {
            let consumer_peer_id = state.endpoint.id().to_string();
            let already_bound = state
                .ticket_store
                .is_consumer_bound(&record.id, &consumer_peer_id)
                .await
                .unwrap_or(false);

            if matches!(record.status, TicketStatus::Revoked | TicketStatus::Expired)
                || (record.status == TicketStatus::Claimed && !already_bound)
            {
                return Err((
                    StatusCode::BAD_REQUEST,
                    Json(serde_json::json!({ "error": "ticket unavailable" })),
                ));
            }

            // Evaluate Cedar policy
            if let Some(ref cedar_text) = record.cedar_policy {
                let now_ts = chrono::Utc::now().timestamp();
                let consumer_count = state
                    .ticket_store
                    .get_consumer_count(&record.id)
                    .await
                    .unwrap_or(record.use_count);
                let ctx = ticket_policy::JoinContext {
                    current_timestamp: now_ts,
                    // Bound consumers can re-join without consuming additional uses.
                    use_count: if already_bound { 0 } else { consumer_count },
                };
                let decision = state.policy_engine.evaluate_join(
                    &record.id,
                    &record.share_id,
                    cedar_text,
                    &ctx,
                );
                if !decision.allowed {
                    return Err((
                        StatusCode::FORBIDDEN,
                        Json(
                            serde_json::json!({ "error": format!("policy denied: {}", decision.reason) }),
                        ),
                    ));
                }
            }

            Some((record, already_bound, consumer_peer_id))
        } else {
            None
        }
    };

    // ── Entitlement validation ───────────────────────────────────────────
    // When an entitlement ID is supplied, validate it before proceeding with
    // the Iroh import.  The requester's identity comes from this node's own
    // endpoint ID (self-join) — in production P2P the issuer would use the
    // connection-level nodeId, but locally both sides are the same process.
    let entitlement_to_claim = if consumed_local_ticket.is_some() {
        // Entitlement is required for locally-issued tickets.
        if input.entitlement_id.is_empty() {
            return Err((
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({ "error": "entitlementId is required" })),
            ));
        }

        let ent_id = &input.entitlement_id;
        let requester_node_id = state.endpoint.id().to_string();
        let ent = state
            .ticket_store
            .get_entitlement_by_id(ent_id)
            .await
            .map_err(|e| {
                eprintln!("[shareJoin] entitlement lookup error: {e}");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(serde_json::json!({ "error": "entitlement lookup failed" })),
                )
            })?
            .ok_or_else(|| {
                (
                    StatusCode::BAD_REQUEST,
                    Json(serde_json::json!({ "error": "entitlement not found" })),
                )
            })?;

        // Verify the entitlement belongs to the ticket being joined.
        // Without this check, an attacker could present a valid entitlement
        // from ticket T1 when joining with ticket T2.
        if let Some((ref record, _, _)) = consumed_local_ticket
            && ent.issued_ticket_id != record.id
        {
            return Err((
                StatusCode::FORBIDDEN,
                Json(serde_json::json!({ "error": "entitlement does not belong to this ticket" })),
            ));
        }

        // Status gate
        if matches!(ent.status, TicketStatus::Revoked | TicketStatus::Expired) {
            return Err((
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({ "error": "entitlement unavailable" })),
            ));
        }
        if ent.status == TicketStatus::Claimed {
            // Allow re-join only if bound to the same node
            if ent.grantee_node_id.as_deref() != Some(&requester_node_id) {
                return Err((
                    StatusCode::FORBIDDEN,
                    Json(serde_json::json!({ "error": "entitlement claimed by another node" })),
                ));
            }
        }

        // Grantee binding check
        if let Some(ref bound) = ent.grantee_node_id
            && *bound != requester_node_id
        {
            return Err((
                StatusCode::FORBIDDEN,
                Json(serde_json::json!({ "error": "entitlement bound to a different node" })),
            ));
        }

        // Cedar policy evaluation for entitlement
        if let Some(ref cedar_text) = ent.cedar_policy {
            let now_ts = chrono::Utc::now().timestamp();
            let ctx = ticket_policy::JoinContext {
                current_timestamp: now_ts,
                use_count: ent.use_count,
            };
            let decision = state.policy_engine.evaluate_entitlement_join(
                &ent.entitlement_id,
                &consumed_local_ticket
                    .as_ref()
                    .map(|(r, _, _)| r.share_id.clone())
                    .unwrap_or_default(),
                cedar_text,
                &ctx,
            );
            if !decision.allowed {
                return Err((
                    StatusCode::FORBIDDEN,
                    Json(
                        serde_json::json!({ "error": format!("entitlement policy denied: {}", decision.reason) }),
                    ),
                ));
            }
        }

        Some((ent, requester_node_id))
    } else {
        None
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

    // ── Foreign-ticket entitlement enforcement ──────────────────────────
    // Local tickets are already validated above against this node's own
    // entitlement store.  For foreign tickets, perform a network-level claim
    // against the issuing owner so that:
    //   • the owner verifies and binds the entitlement to this node,
    //   • the owner records a per-share peer grant,
    //   • the owner whitelists this peer so the reverse iroh-docs sync
    //     connection is admitted in Strict mode.
    //
    // We try each node in the ticket sequentially (typical tickets contain a
    // single owner node).  Any explicit owner-side denial aborts the join;
    // pure transport errors fall through to the next node.
    if consumed_local_ticket.is_none() {
        if input.entitlement_id.is_empty() {
            return Err((
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({ "error": "entitlementId is required" })),
            ));
        }
        let mut last_err: Option<String> = None;
        let mut accepted = false;
        for node in &ticket.nodes {
            match entitlement_claim::claim_entitlement_remote(
                &state.endpoint,
                node.clone(),
                &input.ticket,
                &input.entitlement_id,
            )
            .await
            {
                Ok(resp) => {
                    if resp.ok {
                        accepted = true;
                        break;
                    } else {
                        // Explicit denial from this owner — surface the reason.
                        return Err((
                            StatusCode::FORBIDDEN,
                            Json(serde_json::json!({
                                "error": format!(
                                    "entitlement claim denied by {}: {}",
                                    node.id,
                                    resp.error.unwrap_or_else(|| "denied".into())
                                ),
                            })),
                        ));
                    }
                }
                Err(e) => {
                    last_err = Some(format!("{e:#}"));
                    continue;
                }
            }
        }
        if !accepted {
            return Err((
                StatusCode::FORBIDDEN,
                Json(serde_json::json!({
                    "error": format!(
                        "could not claim entitlement against any ticket node: {}",
                        last_err.unwrap_or_else(|| "unknown".into())
                    ),
                })),
            ));
        }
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

    let ticket_peer_id_strings: Vec<String> =
        ticket.nodes.iter().map(|n| n.id.to_string()).collect();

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
    let grant_cap = if capability == "Write" {
        peer_grant_store::GrantCapability::Write
    } else {
        peer_grant_store::GrantCapability::Read
    };
    let ent_id_ref = entitlement_to_claim
        .as_ref()
        .map(|(ent, _)| ent.entitlement_id.as_str());
    let share_id_str = doc.id().to_string();
    for peer_id in &ticket_peer_id_strings {
        if let Err(e) = state
            .ticket_store
            .upsert_peer_grant(peer_id, &share_id_str, grant_cap, ent_id_ref)
            .await
        {
            eprintln!("[shareJoin] Failed to record peer grant: {e}");
        }
    }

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

    // Consume the local ticket only after a successful join.
    let consumed_local_ticket_id =
        if let Some((record, already_bound, consumer_peer_id)) = &consumed_local_ticket {
            if !already_bound {
                let newly_bound = state
                    .ticket_store
                    .bind_consumer(&record.id, consumer_peer_id)
                    .await
                    .unwrap_or(false);
                if newly_bound {
                    let new_count = state
                        .ticket_store
                        .increment_use_count(&record.id)
                        .await
                        .unwrap_or(record.use_count + 1);

                    let max_uses = record.constraints.iter().find_map(|c| match c {
                        TicketConstraint::MaxUses { max } => Some(*max),
                        #[allow(unreachable_patterns)]
                        _ => None,
                    });

                    if let Some(max) = max_uses
                        && new_count >= max
                    {
                        state
                            .ticket_store
                            .update_status(&record.id, &TicketStatus::Claimed)
                            .await
                            .ok();
                    }
                }
            }
            Some(record.id.clone())
        } else {
            None
        };

    // Claim entitlement after successful join.
    if let Some((ent, requester_node_id)) = &entitlement_to_claim
        && let Err(e) = state
            .ticket_store
            .claim_entitlement(&ent.entitlement_id, requester_node_id)
            .await
    {
        eprintln!(
            "[shareJoin] Failed to claim entitlement {}: {}",
            ent.entitlement_id, e
        );
    }

    let joined_id = next_ticket_id(&state);
    let joined_record = StoredJoinedTicket {
        id: joined_id.clone(),
        share_id: doc.id().to_string(),
        ticket: raw_ticket,
        joined_at: chrono::Utc::now().to_rfc3339(),
        root_path: root_path.clone(),
        issued_ticket_id: consumed_local_ticket_id,
    };
    state.ticket_store.insert_joined(&joined_record).await.ok();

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

    // Revoke all issued tickets for this share and cascade to entitlements
    if let Ok(tickets) = state.ticket_store.list_issued().await {
        for t in &tickets {
            if t.share_id == input.share_id && t.status == TicketStatus::Pending {
                state
                    .ticket_store
                    .revoke_all_entitlements_for_ticket(&t.id)
                    .await
                    .ok();
            }
        }
    }
    state
        .ticket_store
        .revoke_all_for_share(&input.share_id)
        .await
        .ok();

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
