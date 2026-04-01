pub mod auth;
pub mod fs;
pub mod mirror_state;
pub mod permissions;
pub mod reconciler;
pub mod sync;
pub mod trusted_peers;

use std::{path::PathBuf, str::FromStr, sync::Arc, time::Duration};

use axum::{
    Json, Router,
    extract::State,
    http::StatusCode,
    routing::{get, post},
};
use futures_util::StreamExt;
use iroh::{Endpoint, endpoint::presets, protocol::Router as IrohRouter};
use iroh_blobs::{BlobsProtocol, ALPN as BLOBS_ALPN, api::Store as BlobsStore, store::fs::FsStore};
use iroh_docs::{ALPN as DOCS_ALPN, api::DocsApi, protocol::Docs, store::Query};
use iroh_gossip::{ALPN as GOSSIP_ALPN, net::Gossip};
use serde::{Deserialize, Serialize};
use trusted_peers::TrustedPeersStore;

use auth::AuthHook;
use fs::WatcherManager;
use mirror_state::{MirrorStateStore, PathKind};
use permissions::PermissionStore;
use sync::ReadSyncManager;
use reconciler::{IncomingManifestEntry, ReconcilerConfig};

const SHARE_JOIN_IMPORT_TIMEOUT: Duration = Duration::from_secs(10);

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
}

/// Handles returned from [`create_app`] for graceful shutdown in the caller.
pub struct ServerHandles {
    pub endpoint: Endpoint,
    pub watchers: WatcherManager,
    pub read_sync: Arc<ReadSyncManager>,
}

impl ServerHandles {
    pub async fn close(self) {
        self.read_sync.stop_all().await;
        self.watchers.stop_all().await;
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
    std::fs::create_dir_all(&data_dir)?;
    std::fs::create_dir_all(data_dir.join("blobs"))?;
    std::fs::create_dir_all(data_dir.join("docs"))?;

    let endpoint = Endpoint::builder(presets::N0)
        .hooks(auth_hook.clone())
        .bind()
        .await?;

    let fs_store = FsStore::load(data_dir.join("blobs")).await?;
    let blobs_store: BlobsStore = fs_store.into();

    let gossip = Gossip::builder().spawn(endpoint.clone());

    let docs = Docs::persistent(data_dir.join("docs"))
        .spawn(endpoint.clone(), blobs_store.clone(), gossip.clone())
        .await?;

    let docs_api = Arc::new(docs.api().clone());
    let trusted_peers = Arc::new(
        TrustedPeersStore::load(data_dir.join("trusted_peers.json")).await?,
    );
    let mirror_state = Arc::new(
        MirrorStateStore::load(data_dir.join("mirror_state.sqlite3")).await?,
    );

    let permissions =
        Arc::new(PermissionStore::load(data_dir.join("permissions.json")).await?);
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
    let _iroh_router = IrohRouter::builder(endpoint.clone())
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
            {
                if let Err(e) = watcher_manager
                    .start_watcher(doc_id, PathBuf::from(root_path))
                    .await
                {
                    eprintln!("Failed to restore watcher for {}: {}", doc_id, e);
                }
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
    });

    // Restore background read-mirror sync workers.
    if let Ok(configs) = state.mirror_state.list_read_mirror_configs().await {
        for cfg in configs {
            match iroh_docs::NamespaceId::from_str(&cfg.share_id) {
                Ok(doc_id) => {
                    start_read_sync_background(state.clone(), doc_id, PathBuf::from(cfg.root_path)).await;
                }
                Err(err) => {
                    eprintln!("[read-sync] Skipping invalid persisted share id '{}': {}", cfg.share_id, err);
                }
            }
        }
    }

    let app = Router::new()
        .route("/api/nodeInfo", get(node_info))
        .route("/api/sharesList", get(shares_list))
        .route("/api/shareCreate", post(share_create))
        .route("/api/shareTicket", post(share_ticket))
        .route("/api/shareJoin", post(share_join))
        .route("/api/shareSyncProgress", get(share_sync_progress))
        .with_state(state.clone());

    Ok((
        app,
        ServerHandles {
            endpoint,
            watchers: watcher_manager,
            read_sync,
        },
        state,
    ))
}

/// Run the production server (reads config from environment).
pub async fn run() -> anyhow::Result<()> {
    use tokio::net::TcpListener;

    let workspace_root = std::env::current_dir()?;
    let _ = dotenvy::from_filename(
        workspace_root.join("packages/backend/.env.local"),
    );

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

    let auth_hook = AuthHook::from_env();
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

async fn node_info(State(state): State<Arc<AppState>>) -> Json<serde_json::Value> {
    let node_id = state.endpoint.id().to_string();
    let endpoint_addr = state.endpoint.addr();
    let relay_url = endpoint_addr.relay_urls().next().map(|u| u.to_string());
    let addresses: Vec<String> = endpoint_addr.ip_addrs().map(|a| a.to_string()).collect();
    let active_watchers = state.watchers.active_watcher_count().await;
    let whitelisted_peers = state.auth.peer_count();

    Json(serde_json::json!({
        "nodeId": node_id,
        "nodeAddr": {
            "nodeId": node_id,
            "relayUrl": relay_url,
            "addresses": addresses
        },
        "activeWatchers": active_watchers,
        "whitelistedPeers": whitelisted_peers
    }))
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

// ── Shared types ─────────────────────────────────────────────────────────────

#[derive(Serialize)]
pub struct Share {
    pub id: String,
    pub name: Option<String>,
    #[serde(rename = "createdAt")]
    pub created_at: Option<String>,
    #[serde(rename = "rootPath")]
    pub root_path: Option<String>,
    pub capability: String,
}

#[derive(Deserialize)]
struct ShareSyncProgressQuery {
    #[serde(rename = "shareId")]
    share_id: String,
}

#[derive(Serialize)]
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

async fn shares_list(State(state): State<Arc<AppState>>) -> Json<Vec<Share>> {
    let mut shares = Vec::new();

    if let Ok(mut stream) = state.docs.list().await {
        while let Some(Ok((doc_id, capability))) = stream.next().await {
            let name = read_doc_string_key(&state, &doc_id, "meta:name").await;
            let created_at =
                read_doc_string_key(&state, &doc_id, "meta:createdAt").await;
            let root_path =
                read_doc_string_key(&state, &doc_id, "meta:rootPath").await;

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

async fn share_sync_progress(
    State(state): State<Arc<AppState>>,
    axum::extract::Query(query): axum::extract::Query<ShareSyncProgressQuery>,
) -> Result<Json<ShareSyncProgressResponse>, (StatusCode, Json<serde_json::Value>)> {
    let progress = state.read_sync.get_progress(&query.share_id).await.ok_or_else(|| {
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

#[derive(Deserialize)]
struct ShareCreateInput {
    name: String,
    #[serde(rename = "rootPath")]
    root_path: Option<String>,
}

async fn share_create(
    State(state): State<Arc<AppState>>,
    Json(input): Json<ShareCreateInput>,
) -> Json<Share> {
    let doc = state.docs.create().await.unwrap();
    let author_id = state.docs.author_default().await.unwrap();
    let created_at = chrono::Utc::now().to_rfc3339();

    doc.set_bytes(author_id, "meta:name", input.name.as_bytes().to_vec())
        .await
        .unwrap();
    doc.set_bytes(
        author_id,
        "meta:createdAt",
        created_at.as_bytes().to_vec(),
    )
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

    Json(Share {
        id: doc.id().to_string(),
        name: Some(input.name),
        created_at: Some(created_at),
        root_path: input.root_path,
        capability: "Write".to_string(),
    })
}

#[derive(Deserialize)]
struct ShareTicketInput {
    #[serde(rename = "docId")]
    doc_id: String,
    mode: String,
}

async fn share_ticket(
    State(state): State<Arc<AppState>>,
    Json(input): Json<ShareTicketInput>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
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

    Ok(Json(serde_json::json!({ "ticket": ticket.to_string() })))
}

#[derive(Deserialize)]
struct ShareJoinInput {
    ticket: String,
    #[serde(rename = "rootPath")]
    root_path: Option<String>,
}

async fn share_join(
    State(state): State<Arc<AppState>>,
    Json(input): Json<ShareJoinInput>,
) -> Result<Json<Share>, (StatusCode, Json<serde_json::Value>)> {
    use std::str::FromStr;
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

    let ticket_peer_ids: Vec<iroh::EndpointId> =
        ticket.nodes.iter().map(|n| n.id).collect();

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

            // Run one immediate sync for fast first-use UX, then continue in background.
            if let Err(err) = sync_read_mirror_once(&state, doc.id(), PathBuf::from(path)).await {
                state
                    .read_sync
                    .set_error(&doc.id().to_string(), format!("initial sync failed: {}", err))
                    .await;
            }
            start_read_sync_background(state.clone(), doc.id(), PathBuf::from(path)).await;
        }
    }

    Ok(Json(Share {
        id: doc.id().to_string(),
        name: None,
        created_at: None,
        root_path,
        capability: capability.to_string(),
    }))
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
            Ok(Err(err)) => return Err(err.into()),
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

    state
        .read_sync
        .set_progress(
            &share_id,
            "applying-plan",
            0,
            Some(plan.actions.len() as u64),
            format!("Applying {} planned filesystem operations", plan.actions.len()),
        )
        .await;

    // Pre-fetch all needed bytes asynchronously before blocking apply
    #[derive(Debug, Clone)]
    struct FsApplyWork {
        action: reconciler::ReconciliationAction,
        bytes: Option<bytes::Bytes>,
    }

    let mut apply_batch = Vec::with_capacity(plan.actions.len());
    for action in plan.actions {
        let bytes = match &action {
            reconciler::ReconciliationAction::Create {
                content_hash, ..
            }
            | reconciler::ReconciliationAction::Update {
                new_content_hash: content_hash,
                ..
            }
            | reconciler::ReconciliationAction::Rename {
                content_hash, ..
            } => {
                let hash = iroh_blobs::Hash::from_str(content_hash)?;
                Some(state.blobs.get_bytes(hash).await?)
            }
            reconciler::ReconciliationAction::Delete { .. } => None,
        };
        apply_batch.push(FsApplyWork { action, bytes });
    }

    // Apply all filesystem operations in a single blocking call
    #[derive(Debug)]
    struct FsApplyResult {
        relative_path: String,
        kind: FsApplyResultKind,
    }

    #[derive(Debug)]
    enum FsApplyResultKind {
        /// Operation succeeded; includes metadata to persist
        Success {
            path_kind: PathKind,
            content_hash: Option<String>,
            last_seen_revision: Option<String>,
        },
        /// Operation succeeded for Delete
        DeleteSuccess,
        /// Operation failed; includes error message and which path was affected
        Error { message: String },
    }

    let apply_results = tokio::task::spawn_blocking({
        let root_path = root_path.clone();
        move || {
            let mut results = Vec::new();
            for work in apply_batch {
                match work.action {
                    reconciler::ReconciliationAction::Create {
                        relative_path,
                        content_hash,
                        last_seen_revision,
                    } => {
                        let full_path = root_path.join(&relative_path);
                        if let Some(parent) = full_path.parent() {
                            let _ = std::fs::create_dir_all(parent);
                        }
                        match std::fs::write(&full_path, work.bytes.unwrap_or_default()) {
                            Ok(()) => {
                                results.push(FsApplyResult {
                                    relative_path,
                                    kind: FsApplyResultKind::Success {
                                        path_kind: PathKind::Mirrored,
                                        content_hash: Some(content_hash),
                                        last_seen_revision: Some(last_seen_revision),
                                    },
                                });
                            }
                            Err(err) => {
                                results.push(FsApplyResult {
                                    relative_path,
                                    kind: FsApplyResultKind::Error {
                                        message: format!("write failed: {}", err),
                                    },
                                });
                            }
                        }
                    }
                    reconciler::ReconciliationAction::Update {
                        relative_path,
                        new_content_hash: content_hash,
                        last_seen_revision,
                        ..
                    } => {
                        let full_path = root_path.join(&relative_path);
                        if let Some(parent) = full_path.parent() {
                            let _ = std::fs::create_dir_all(parent);
                        }
                        match std::fs::write(&full_path, work.bytes.unwrap_or_default()) {
                            Ok(()) => {
                                results.push(FsApplyResult {
                                    relative_path,
                                    kind: FsApplyResultKind::Success {
                                        path_kind: PathKind::Mirrored,
                                        content_hash: Some(content_hash),
                                        last_seen_revision: Some(last_seen_revision),
                                    },
                                });
                            }
                            Err(err) => {
                                results.push(FsApplyResult {
                                    relative_path,
                                    kind: FsApplyResultKind::Error {
                                        message: format!("write failed: {}", err),
                                    },
                                });
                            }
                        }
                    }
                    reconciler::ReconciliationAction::Delete { relative_path } => {
                        let full_path = root_path.join(&relative_path);
                        match std::fs::remove_file(&full_path) {
                            Ok(()) => {
                                results.push(FsApplyResult {
                                    relative_path,
                                    kind: FsApplyResultKind::DeleteSuccess,
                                });
                            }
                            Err(err) if err.kind() != std::io::ErrorKind::NotFound => {
                                results.push(FsApplyResult {
                                    relative_path,
                                    kind: FsApplyResultKind::Error {
                                        message: format!("delete failed: {}", err),
                                    },
                                });
                            }
                            Err(_) => {
                                // NotFound is not an error; the file is already gone
                                results.push(FsApplyResult {
                                    relative_path,
                                    kind: FsApplyResultKind::DeleteSuccess,
                                });
                            }
                        }
                    }
                    reconciler::ReconciliationAction::Rename {
                        from_path,
                        to_path,
                        content_hash,
                        last_seen_revision,
                    } => {
                        let from_full = root_path.join(&from_path);
                        let to_full = root_path.join(&to_path);
                        if let Some(parent) = to_full.parent() {
                            let _ = std::fs::create_dir_all(parent);
                        }
                        if std::fs::rename(&from_full, &to_full).is_ok() {
                            results.push(FsApplyResult {
                                relative_path: to_path,
                                kind: FsApplyResultKind::Success {
                                    path_kind: PathKind::Mirrored,
                                    content_hash: Some(content_hash),
                                    last_seen_revision: Some(last_seen_revision),
                                },
                            });
                        } else {
                            // Fallback: write file to destination and delete source
                            if let Ok(()) = std::fs::write(&to_full, work.bytes.unwrap_or_default()) {
                                let _ = std::fs::remove_file(&from_full);
                                results.push(FsApplyResult {
                                    relative_path: to_path,
                                    kind: FsApplyResultKind::Success {
                                        path_kind: PathKind::Mirrored,
                                        content_hash: Some(content_hash),
                                        last_seen_revision: Some(last_seen_revision),
                                    },
                                });
                            } else {
                                results.push(FsApplyResult {
                                    relative_path: to_path,
                                    kind: FsApplyResultKind::Error {
                                        message: "rename failed and fallback write also failed".to_string(),
                                    },
                                });
                            }
                        }
                    }
                }
            }
            results
        }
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
                if let Some(hash) = content_hash {
                    if let Some(rev) = last_seen_revision {
                        state
                            .mirror_state
                            .upsert_entry(&share_id, &result.relative_path, path_kind, Some(&hash), Some(&rev))
                            .await?;
                    }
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
                if let Err(err) = sync_read_mirror_once(&task_state, doc_id, root_path.clone()).await {
                    task_state
                        .read_sync
                        .set_error(&share_id, format!("sync failed: {}", err))
                        .await;
                }
            }
        })
        .await;
}
