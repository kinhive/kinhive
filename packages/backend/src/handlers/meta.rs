//! Metadata and utility handlers: OpenAPI schema, node info, mount listing, content provider stats.

use std::sync::Arc;

use axum::extract::Query;
use axum::{Json, extract::State};

use crate::AppState;
use crate::api_types::{ErrorResponse, MountInfoResponse, NodeAddrResponse, NodeInfoResponse};
use crate::error::AppError;
use crate::fs::{MountDescriptor, load_mount_descriptors};
use crate::store::content_provider_registry::ProviderStats;

use crate::ApiDoc;

#[utoipa::path(
    get,
    path = "/api/openapi.json",
    responses((status = 200, description = "OpenAPI schema", body = serde_json::Value))
)]
pub async fn openapi_json() -> Json<serde_json::Value> {
    Json(openapi_json_value())
}

pub fn openapi_json_value() -> serde_json::Value {
    use utoipa::OpenApi;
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
pub async fn node_info(State(state): State<Arc<AppState>>) -> Json<NodeInfoResponse> {
    Json(node_info_payload(&state).await)
}

/// The `/api/nodeInfo` payload, shared with the diagnostics bundle so the
/// archive member is the same value the endpoint serves.
pub async fn node_info_payload(state: &AppState) -> NodeInfoResponse {
    let node_id = state.our_node_id.clone();
    let endpoint_addr = state.endpoint.addr();
    let relay_url = endpoint_addr.relay_urls().next().map(|u| u.to_string());
    let addresses: Vec<String> = endpoint_addr.ip_addrs().map(|a| a.to_string()).collect();
    let active_watchers = state.watchers.active_watcher_count().await;
    let whitelisted_peers = state.auth.peer_count();

    NodeInfoResponse {
        node_id: node_id.clone(),
        node_addr: NodeAddrResponse {
            node_id,
            relay_url,
            addresses,
        },
        active_watchers,
        whitelisted_peers,
        build: crate::build_info::stamp(),
    }
}

fn load_mounts() -> anyhow::Result<Vec<MountInfoResponse>> {
    Ok(load_mount_descriptors()?
        .into_iter()
        .map(|mount: MountDescriptor| {
            let is_directory = mount.is_directory();
            MountInfoResponse {
                source: mount.source,
                target: mount.target,
                fs_type: mount.fs_type,
                is_read_only: mount.is_read_only,
                is_directory,
            }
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
pub async fn mounts_list() -> Result<Json<Vec<MountInfoResponse>>, AppError> {
    let mounts =
        load_mounts().map_err(|e| AppError::internal(format!("failed to inspect mounts: {e}")))?;

    Ok(Json(mounts))
}

// ── Content provider registry ─────────────────────────────────────────────────

#[derive(serde::Deserialize)]
pub struct ContentProvidersQuery {
    #[serde(rename = "spaceId")]
    pub space_id: Option<String>,
}

#[utoipa::path(
    get,
    path = "/api/contentProviders",
    params(("spaceId" = Option<String>, Query, description = "Optional space ID to filter stats")),
    responses(
        (status = 200, description = "Content provider statistics", body = [ProviderStats]),
    )
)]
pub async fn content_providers_list(
    State(state): State<Arc<AppState>>,
    Query(query): Query<ContentProvidersQuery>,
) -> Json<Vec<ProviderStats>> {
    Json(content_provider_stats(&state, query.space_id.as_deref()).await)
}

/// The `/api/contentProviders` payload, shared with the diagnostics bundle.
pub async fn content_provider_stats(
    state: &AppState,
    space_id: Option<&str>,
) -> Vec<ProviderStats> {
    if let Some(space_id) = space_id {
        vec![state.content_providers.stats_for_space(space_id).await]
    } else {
        state.content_providers.all_stats().await
    }
}
