use std::future::Future;
use std::{sync::Arc, time::Duration};

use anyhow::{Result, anyhow};
use axum::extract::{Request, State};
use axum::http::header;
use axum::middleware::Next;
use axum::response::Response;
use axum::{Router, body::Body};
use http_body_util::BodyExt;
use kinhive_backend::admin_token;
use kinhive_backend::ticket_policy::TicketConstraint;
use kinhive_backend::{
    AppState, ServerHandles, auth::AuthHook, create_app_from_endpoint, create_app_with_state,
};
use rusqlite::{Connection, OptionalExtension};
use tempfile::{TempDir, tempdir};

pub struct TestNode {
    /// Router with this node's admin token attached to unauthenticated
    /// requests, so tests can exercise routes without repeating credentials.
    pub app: Router,
    /// The raw production router: requests reach it exactly as a client would
    /// send them (no credential injection) — use for auth behaviour tests.
    pub app_unauthed: Router,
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
        let secret_key = kinhive_backend::load_or_create_secret_key(data_dir.path())?;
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
        let token: Arc<str> = Arc::from(admin_token::load_or_create_admin_token(data_dir.path())?);
        Ok(Self {
            app: with_test_credentials(app.clone(), token),
            app_unauthed: app,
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

/// Attaches `token` to requests that carry no `Authorization` header — the
/// test-side equivalent of an operator client that is already signed in.
/// Requests that do carry a header are left untouched so auth behaviour stays
/// observable.
pub fn with_test_credentials(app: Router, token: Arc<str>) -> Router {
    app.layer(axum::middleware::from_fn_with_state(
        token,
        |State(token): State<Arc<str>>, mut request: Request, next: Next| async move {
            if !request.headers().contains_key(header::AUTHORIZATION)
                && let Ok(value) = format!("Bearer {token}").parse()
            {
                request.headers_mut().insert(header::AUTHORIZATION, value);
            }
            next.run(request).await
        },
    ))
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
    let token: Arc<str> = Arc::from(admin_token::load_or_create_admin_token(dir.path())?);
    let result = f(with_test_credentials(router, token), dir).await;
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
    let token: Arc<str> = Arc::from(admin_token::load_or_create_admin_token(dir.path())?);
    let result = f(with_test_credentials(router, token), state, dir).await;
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

/// Read a fetched blob back into memory.
///
/// The share-path fetcher hands back a source that streams out of the store
/// rather than the blob's bytes; a test that asserts on content drains it
/// through this helper. The drain runs on the blocking pool because reading a
/// chunk blocks the calling thread.
pub async fn blob_content(source: kinhive_backend::sync::BlobSource) -> Vec<u8> {
    tokio::task::spawn_blocking(move || {
        let mut source = source;
        let mut out = Vec::new();
        while let Some(chunk) = kinhive_backend::sync::ChunkSource::next_chunk(&mut source) {
            out.extend_from_slice(&chunk.expect("read blob chunk"));
        }
        out
    })
    .await
    .expect("drain blob source")
}
