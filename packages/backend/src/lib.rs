pub mod auth;
pub mod permissions;
pub mod trusted_peers;
pub mod watcher;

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
use permissions::PermissionStore;
use watcher::WatcherManager;

const SHARE_JOIN_IMPORT_TIMEOUT: Duration = Duration::from_secs(10);

// ── Shared application state ─────────────────────────────────────────────────

#[derive(Clone)]
pub struct AppState {
    pub endpoint: Endpoint,
    pub docs: Arc<DocsApi>,
    pub blobs: BlobsStore,
    pub watchers: WatcherManager,
    pub auth: AuthHook,
    pub trusted_peers: Arc<TrustedPeersStore>,
    pub permissions: Arc<PermissionStore>,
}

/// Handles returned from [`create_app`] for graceful shutdown in the caller.
pub struct ServerHandles {
    pub endpoint: Endpoint,
    pub watchers: WatcherManager,
}

impl ServerHandles {
    pub async fn close(self) {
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

    let permissions =
        Arc::new(PermissionStore::load(data_dir.join("permissions.json")).await?);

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
        trusted_peers,
        permissions,
    });

    let app = Router::new()
        .route("/api/nodeInfo", get(node_info))
        .route("/api/sharesList", get(shares_list))
        .route("/api/shareCreate", post(share_create))
        .route("/api/shareTicket", post(share_ticket))
        .route("/api/shareJoin", post(share_join))
        .with_state(state);

    Ok((app, ServerHandles { endpoint, watchers: watcher_manager }))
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
    #[serde(rename = "peerId", default)]
    peer_id: Option<String>,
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

    // Write tickets require an explicit peer and stored write capability.
    if input.mode == "Write" {
        let peer_id_str = input.peer_id.as_ref().ok_or_else(|| {
            (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({
                    "error": "peerId is required for Write tickets"
                })),
            )
        })?;

        let peer_id = iroh::EndpointId::from_str(peer_id_str).map_err(|_| {
            (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({ "error": "invalid peer id" })),
            )
        })?;

        if !state.auth.is_allowed(&peer_id) {
            return Err((
                StatusCode::FORBIDDEN,
                Json(serde_json::json!({
                    "error": "peer is not whitelisted"
                })),
            ));
        }

        let can_write = state
            .permissions
            .can_access(peer_id, doc_id, permissions::Capability::Write)
            .await;

        if !can_write {
            return Err((
                StatusCode::FORBIDDEN,
                Json(serde_json::json!({
                    "error": "peer does not have write permission for this share"
                })),
            ));
        }
    }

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
        None
    };

    if let Some(ref path) = root_path {
        if let Err(e) = state
            .watchers
            .start_watcher(doc.id(), PathBuf::from(path))
            .await
        {
            eprintln!("[shareJoin] Failed to start watcher: {}", e);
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
