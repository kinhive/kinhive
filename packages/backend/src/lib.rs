//! Kinhive backend.
//!
//! `app_state` holds the shared state handed to every handler, `routes` the
//! HTTP route table and OpenAPI document, and `startup` the node construction
//! and the app factory. Those items are re-exported here, which keeps
//! `kinhive_backend::AppState` and the app factories as the public API.

#![warn(clippy::print_stdout, clippy::print_stderr)]

pub mod admin_token;
pub mod api_types;
mod app_state;
pub mod backoff;
pub mod build_info;
pub mod config;
pub mod doc_keys;
pub mod domain;
pub mod error;
pub mod fs;
pub mod handlers;
pub mod protocol;
pub mod reconciler;
mod routes;
pub mod services;
pub mod space_shadow;
mod startup;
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

pub use protocol::auth;
pub use protocol::blob_auth;
pub use protocol::entitlement_claim;
pub use protocol::reshare_write;

pub use app_state::{AppState, ServerHandles};
pub use doc_keys::{namespace_from_space_id, space_id_from_namespace};
pub use domain::events;
pub use domain::peer_reducer;
pub use domain::reducer;
pub use domain::space::{SpaceCapability, SpaceId};
pub use domain::space_invite;
pub use domain::sync_reducer;
pub use domain::ticket_policy;
pub use domain::ticket_reducer;
pub use domain::trust_reducer;
pub use handlers::peer_api;
pub(crate) use routes::ApiDoc;
pub use routes::build_router;
pub use startup::{
    create_app, create_app_from_endpoint, create_app_with_state, load_or_create_secret_key,
};
pub use store::event_emitter;

pub use handlers::meta::{openapi_json_pretty, openapi_json_value};

use std::path::PathBuf;

use crate::auth::{AuthHook, AuthMode};
use crate::startup::{parse_stats_port, shutdown_signal, stats_bind_hosts};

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

    let port = parse_stats_port(std::env::var("BACKEND_STATS_PORT").ok())?;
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
