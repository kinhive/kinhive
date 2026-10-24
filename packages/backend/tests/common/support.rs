use std::future::Future;
use std::{sync::Arc, time::Duration};

use anyhow::{Result, anyhow};
use axum::{Router, body::Body, response::Response};
use backend_rs::ticket_policy::TicketConstraint;
use backend_rs::{
    AppState, ServerHandles, auth::AuthHook, create_app_from_endpoint, create_app_with_state,
};
use http::Request;
use http_body_util::BodyExt;
use rusqlite::{Connection, OptionalExtension};
use tempfile::{TempDir, tempdir};

pub struct TestNode {
    pub app: Router,
    pub state: Arc<AppState>,
    pub data_dir: TempDir,
    handles: Option<ServerHandles>,
}

impl TestNode {
    pub async fn start() -> Result<Self> {
        Self::start_in(tempdir()?).await
    }

    pub async fn start_in(data_dir: TempDir) -> Result<Self> {
        let auth_hook = AuthHook::new();
        // Persistent identity across restarts (production stores the key in the
        // data dir): grants and entitlements are bound to the node id.
        let secret_key = backend_rs::load_or_create_secret_key(data_dir.path())?;
        // Relay disabled: both test nodes are on loopback so direct QUIC works,
        // and skipping relay registration avoids external-network round trips.
        let endpoint = iroh::Endpoint::builder(iroh::endpoint::presets::N0)
            .relay_mode(iroh::RelayMode::Disabled)
            .secret_key(secret_key)
            .hooks(auth_hook.clone())
            .bind()
            .await?;
        let (app, handles, state) =
            create_app_from_endpoint(data_dir.path().to_path_buf(), auth_hook, endpoint).await?;
        Ok(Self {
            app,
            state,
            data_dir,
            handles: Some(handles),
        })
    }

    pub fn path(&self) -> &std::path::Path {
        self.data_dir.path()
    }

    pub async fn close(mut self) {
        if let Some(handles) = self.handles.take() {
            handles.close().await;
        }
    }

    /// Close the node but keep the data directory alive for a restart.
    pub async fn close_returning_dir(mut self) -> TempDir {
        if let Some(handles) = self.handles.take() {
            handles.close().await;
        }
        self.data_dir
    }
}

pub fn post_json(uri: &str, body: impl Into<String>) -> Result<Request<Body>> {
    Ok(Request::builder()
        .method("POST")
        .uri(uri)
        .header("Content-Type", "application/json")
        .body(Body::from(body.into()))?)
}

pub fn get_request(uri: &str) -> Result<Request<Body>> {
    Ok(Request::builder()
        .method("GET")
        .uri(uri)
        .body(Body::empty())?)
}

pub async fn json_body(resp: Response) -> Result<serde_json::Value> {
    let bytes = resp.into_body().collect().await?.to_bytes();
    Ok(serde_json::from_slice(&bytes)?)
}

pub async fn wait_until<F, Fut>(timeout: Duration, step: Duration, mut check: F) -> Result<()>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<bool>>,
{
    let started = tokio::time::Instant::now();
    loop {
        if check().await? {
            return Ok(());
        }
        if started.elapsed() >= timeout {
            return Err(anyhow!("condition not met within {:?}", timeout));
        }
        tokio::time::sleep(step).await;
    }
}

/// Context-manager style helper: spins up a fresh Iroh node, runs `f`, then
/// always closes the endpoint gracefully — even if `f` returns early via `?`.
pub async fn with_app<F, Fut>(f: F) -> Result<()>
where
    F: FnOnce(Router, TempDir) -> Fut,
    Fut: Future<Output = Result<()>>,
{
    let dir = tempdir()?;
    let (router, handles, _state) =
        create_app_with_state(dir.path().to_path_buf(), AuthHook::new()).await?;
    let result = f(router, dir).await;
    handles.close().await;
    result
}

pub async fn with_app_state<F, Fut>(f: F) -> Result<()>
where
    F: FnOnce(Router, Arc<AppState>, TempDir) -> Fut,
    Fut: Future<Output = Result<()>>,
{
    let dir = tempdir()?;
    let (router, handles, state) =
        create_app_with_state(dir.path().to_path_buf(), AuthHook::new()).await?;
    let result = f(router, state, dir).await;
    handles.close().await;
    result
}

pub fn table_exists(db: &Connection, table: &str) -> Result<bool> {
    let found: Option<i64> = db
        .query_row(
            "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1",
            [table],
            |row| row.get(0),
        )
        .optional()?;
    Ok(found.is_some())
}

pub fn max_uses_from_constraints(constraints: &[TicketConstraint]) -> u64 {
    constraints
        .iter()
        .find_map(|constraint| match constraint {
            TicketConstraint::MaxUses { max } => Some(*max),
            #[allow(unreachable_patterns)]
            _ => None,
        })
        .unwrap_or(1)
}
