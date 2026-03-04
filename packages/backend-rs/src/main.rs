mod watcher;

use std::sync::Arc;
use axum::{
    routing::{get, post},
    Router as AxumRouter, Json, extract::State,
};
use futures_util::StreamExt;
use tokio::net::TcpListener;

use iroh::{protocol::Router as IrohRouter, Endpoint};
use iroh_blobs::{store::fs::FsStore, BlobsProtocol, ALPN as BLOBS_ALPN, api::Store as BlobsStore};
use iroh_docs::{protocol::Docs, ALPN as DOCS_ALPN, api::DocsApi, store::Query};
use iroh_gossip::{net::Gossip, ALPN as GOSSIP_ALPN};
use serde::{Deserialize, Serialize};
use watcher::WatcherManager;

#[derive(Clone)]
struct AppState {
    endpoint: Endpoint,
    docs: Arc<DocsApi>,
    blobs: BlobsStore,
    watchers: WatcherManager,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let workspace_root = std::env::current_dir()?;
    let _ = dotenvy::from_filename(workspace_root.join("packages/backend/.env.local"));

    let data_dir = workspace_root.join(".data/iroh");
    std::fs::create_dir_all(&data_dir)?;
    std::fs::create_dir_all(data_dir.join("blobs"))?;
    std::fs::create_dir_all(data_dir.join("docs"))?;

    let endpoint = Endpoint::builder()
        .bind()
        .await?;

    let fs_store = FsStore::load(data_dir.join("blobs")).await?;
    let blobs_store: BlobsStore = fs_store.into();

    let gossip = Gossip::builder().spawn(endpoint.clone());

    let docs = Docs::persistent(data_dir.join("docs"))
        .spawn(endpoint.clone(), blobs_store.clone(), gossip.clone())
        .await?;

    let docs_api = Arc::new(docs.api().clone());

    let _router = IrohRouter::builder(endpoint.clone())
        .accept(BLOBS_ALPN, Arc::new(BlobsProtocol::new(&blobs_store, None)))
        .accept(GOSSIP_ALPN, Arc::new(gossip.clone()))
        .accept(DOCS_ALPN, Arc::new(docs.clone()))
        .spawn();

    // Boot WatcherManager and re-start watchers for any existing shares with a rootPath.
    let watcher_manager = WatcherManager::new(docs_api.clone());
    if let Ok(mut list) = docs_api.list().await {
        while let Some(Ok((doc_id, capability))) = list.next().await {
            if !matches!(capability, iroh_docs::CapabilityKind::Write) {
                continue;
            }
            if let Some(root_path) = read_meta(&docs_api, &blobs_store, &doc_id, "meta:rootPath").await {
                if let Err(e) = watcher_manager
                    .start_watcher(doc_id, std::path::PathBuf::from(root_path))
                    .await
                {
                    eprintln!("Failed to start watcher for {}: {}", doc_id, e);
                }
            }
        }
    }

    let app = AxumRouter::new()
        .route("/api/nodeInfo", get(node_info))
        .route("/api/sharesList", get(shares_list))
        .route("/api/shareCreate", post(share_create))
        .route("/api/shareTicket", post(share_ticket))
        .route("/api/shareJoin", post(share_join))
        .with_state(Arc::new(AppState { 
            endpoint: endpoint.clone(),
            docs: docs_api.clone(),
            blobs: blobs_store.clone(),
            watchers: watcher_manager.clone(),
        }));

    let port = std::env::var("BACKEND_STATS_PORT").unwrap_or("46815".to_string()).parse::<u16>().unwrap();
    let listener = TcpListener::bind(format!("0.0.0.0:{}", port)).await.unwrap();
    println!("Backend API server listening on http://localhost:{}", port);
    axum::serve(listener, app).await.unwrap();
    
    Ok(())
}

async fn node_info(State(state): State<Arc<AppState>>) -> Json<serde_json::Value> {
    let node_id = state.endpoint.id().to_string();
    let endpoint_addr = state.endpoint.addr();

    let relay_url = endpoint_addr.relay_urls().next().map(|u| u.to_string());
    let addresses: Vec<String> = endpoint_addr.ip_addrs().map(|a| a.to_string()).collect();
    let active_watchers = state.watchers.active_watcher_count().await;

    Json(serde_json::json!({
        "nodeId": node_id,
        "nodeAddr": {
            "nodeId": node_id,
            "relayUrl": relay_url,
            "addresses": addresses
        },
        "activeWatchers": active_watchers
    }))
}

/// Low-level helper used during startup (before AppState exists).
async fn read_meta(docs: &DocsApi, blobs: &BlobsStore, doc_id: &iroh_docs::NamespaceId, key: &str) -> Option<String> {
    let doc = docs.open(*doc_id).await.ok()??;
    let entry = doc.get_one(Query::single_latest_per_key().key_exact(key)).await.ok()??;
    let bytes = blobs.get_bytes(entry.content_hash()).await.ok()?;
    String::from_utf8(bytes.to_vec()).ok()
}

async fn read_doc_string_key(state: &AppState, doc_id: &iroh_docs::NamespaceId, key: &str) -> Option<String> {
    read_meta(&state.docs, &state.blobs, doc_id, key).await
}

#[derive(Serialize)]
struct Share {
    id: String,
    name: Option<String>,
    #[serde(rename = "createdAt")]
    created_at: Option<String>,
    #[serde(rename = "rootPath")]
    root_path: Option<String>,
    capability: String,
}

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

#[derive(Deserialize)]
struct ShareCreateInput {
    name: String,
    #[serde(rename = "rootPath")]
    root_path: Option<String>,
}

async fn share_create(State(state): State<Arc<AppState>>, Json(input): Json<ShareCreateInput>) -> Json<Share> {
    let doc = state.docs.create().await.unwrap();
    let author_id = state.docs.author_default().await.unwrap();
    let created_at = chrono::Utc::now().to_rfc3339();
    
    doc.set_bytes(author_id, "meta:name", input.name.as_bytes().to_vec()).await.unwrap();
    doc.set_bytes(author_id, "meta:createdAt", created_at.as_bytes().to_vec()).await.unwrap();

    if let Some(ref path) = input.root_path {
        doc.set_bytes(author_id, "meta:rootPath", path.as_bytes().to_vec()).await.unwrap();
        if let Err(e) = state.watchers
            .start_watcher(doc.id(), std::path::PathBuf::from(path))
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

async fn share_ticket(State(state): State<Arc<AppState>>, Json(input): Json<ShareTicketInput>) -> Json<serde_json::Value> {
    use std::str::FromStr;
    let doc_id = iroh_docs::NamespaceId::from_str(&input.doc_id).unwrap();
    let doc = state.docs.open(doc_id).await.unwrap().unwrap();
    
    let mode = match input.mode.as_str() {
        "Write" => iroh_docs::api::protocol::ShareMode::Write,
        _ => iroh_docs::api::protocol::ShareMode::Read,
    };
    
    let ticket = doc.share(mode, iroh_docs::api::protocol::AddrInfoOptions::RelayAndAddresses).await.unwrap();
    
    Json(serde_json::json!({
        "ticket": ticket.to_string()
    }))
}

#[derive(Deserialize)]
struct ShareJoinInput {
    ticket: String,
}

async fn share_join(State(state): State<Arc<AppState>>, Json(input): Json<ShareJoinInput>) -> Json<Share> {
    use std::str::FromStr;
    let ticket = iroh_docs::DocTicket::from_str(&input.ticket).unwrap();
    let capability = match ticket.capability {
        iroh_docs::Capability::Write(_) => "Write",
        iroh_docs::Capability::Read(_) => "Read",
    };
    
    let doc = state.docs.import(ticket).await.unwrap();
    
    let root_path = if capability == "Write" {
        read_doc_string_key(&state, &doc.id(), "meta:rootPath").await
    } else {
        None
    };

    // Start watching if we own this doc and it has a local path.
    if let Some(ref path) = root_path {
        if let Err(e) = state.watchers
            .start_watcher(doc.id(), std::path::PathBuf::from(path))
            .await
        {
            eprintln!("[shareJoin] Failed to start watcher: {}", e);
        }
    }

    Json(Share {
        id: doc.id().to_string(),
        name: None,
        created_at: None,
        root_path,
        capability: capability.to_string()
    })
}
