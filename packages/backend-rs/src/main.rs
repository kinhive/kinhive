use axum::{
    routing::{get, post},
    Router, Json, extract::State,
};
use std::sync::Arc;
use tokio::net::TcpListener;
use serde::{Deserialize, Serialize};

#[derive(Clone)]
struct AppState {
    // iroh: ...
}

#[tokio::main]
async fn main() {
    let _ = dotenvy::from_filename(".env.local");

    let app = Router::new()
        .route("/api/nodeInfo", get(node_info))
        .route("/api/sharesList", get(shares_list))
        .route("/api/shareCreate", post(share_create))
        .route("/api/shareTicket", post(share_ticket))
        .route("/api/shareJoin", post(share_join))
        .with_state(Arc::new(AppState {}));

    let port = std::env::var("BACKEND_STATS_PORT").unwrap_or("46815".to_string()).parse::<u16>().unwrap();
    let listener = TcpListener::bind(format!("0.0.0.0:{}", port)).await.unwrap();
    println!("Backend API server listening on http://localhost:{}", port);
    axum::serve(listener, app).await.unwrap();
}

async fn node_info(State(_state): State<Arc<AppState>>) -> Json<serde_json::Value> {
    Json(serde_json::json!({
        "nodeId": "test",
        "nodeAddr": {
            "nodeId": "test",
            "relayUrl": null,
            "addresses": []
        },
        "activeWatchers": 0
    }))
}

async fn shares_list(State(_state): State<Arc<AppState>>) -> Json<serde_json::Value> {
    Json(serde_json::json!([]))
}

async fn share_create(State(_state): State<Arc<AppState>>) -> Json<serde_json::Value> {
    Json(serde_json::json!({}))
}

async fn share_ticket(State(_state): State<Arc<AppState>>) -> Json<serde_json::Value> {
    Json(serde_json::json!({}))
}

async fn share_join(State(_state): State<Arc<AppState>>) -> Json<serde_json::Value> {
    Json(serde_json::json!({}))
}
