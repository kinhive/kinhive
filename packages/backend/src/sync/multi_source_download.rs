//! Multi-source blob retrieval for the share path.
//!
//! A blob missing from the local store is fetched by the node's iroh-blobs
//! [`Downloader`], fed by [`RegistryDiscovery`]: only registered providers
//! that granted us `can_sync_from` are tried, one at a time, and a failed
//! provider hands over to the next. Each request is whole-blob from a single
//! provider. Every provider attempt is recorded in `DownloadStatsTracker`.

use std::str::FromStr;
use std::time::{Duration, Instant};

use anyhow::Result;
use bytes::Bytes;
use futures::StreamExt;
use iroh::{Endpoint, EndpointId};
use iroh_blobs::api::Store;
use iroh_blobs::api::downloader::{
    DownloadOptions, DownloadProgressItem, Downloader, SplitStrategy,
};
use iroh_blobs::util::connection_pool;
use tracing::{debug, warn};

use crate::AppState;
use crate::config::AppConfig;
use crate::sync::content_discovery::RegistryDiscovery;

/// Time allowed to connect to one provider before failing over to the next.
const PROVIDER_CONNECT_TIMEOUT: Duration = Duration::from_secs(1);

/// Upper bound on one blob fetch across all its providers.
const FETCH_TIMEOUT: Duration = Duration::from_secs(600);

/// The share-path content downloader, sized from `config`.
pub fn build_content_downloader(
    store: &Store,
    endpoint: &Endpoint,
    config: &AppConfig,
) -> Downloader {
    Downloader::new_with_opts(
        store,
        endpoint,
        connection_pool::Options {
            connect_timeout: PROVIDER_CONNECT_TIMEOUT,
            max_connections: config.max_concurrent_downloads,
            ..Default::default()
        },
    )
}

/// Fetch blob bytes, trying the local store first and then trusted providers.
///
/// Returns `(bytes, was_remote)`; `was_remote` is `true` when at least one
/// provider was contacted (callers batch-announce those hashes).
pub async fn get_bytes_multi_source(
    state: &AppState,
    share_id: &str,
    content_hash: &str,
) -> Result<(Bytes, bool)> {
    let hash = iroh_blobs::Hash::from_str(content_hash)?;

    if let Ok(bytes) = state.blobs.get_bytes(hash).await {
        return Ok((bytes, false));
    }

    let known = state
        .content_providers
        .providers_for(share_id, content_hash)
        .await
        .len();
    if known == 0 {
        anyhow::bail!("no providers known for blob {content_hash} in space {share_id}");
    }

    let discovery = RegistryDiscovery::new(state, share_id);
    let tried = tokio::time::timeout(FETCH_TIMEOUT, fetch(state, hash, discovery))
        .await
        .unwrap_or_else(|_| {
            warn!(hash = %content_hash, "blob fetch timed out");
            0
        });

    if tried == 0 {
        anyhow::bail!(
            "no trusted providers for blob {content_hash} in space {share_id} \
             ({known} providers known but none trusted)"
        );
    }

    match state.blobs.get_bytes(hash).await {
        Ok(bytes) => Ok((bytes, true)),
        Err(e) => Err(anyhow::anyhow!(e).context(format!(
            "all {tried} contacted providers failed for blob {content_hash}"
        ))),
    }
}

/// Drive one download, recording per-provider statistics. Returns how many
/// provider attempts were made.
async fn fetch(state: &AppState, hash: iroh_blobs::Hash, discovery: RegistryDiscovery) -> usize {
    let options = DownloadOptions::new(hash, discovery, SplitStrategy::None);
    let mut events = match state
        .content_downloader
        .download_with_opts(options)
        .stream()
        .await
    {
        Ok(events) => events,
        Err(e) => {
            warn!(hash = %hash, error = %e, "content downloader unavailable");
            return 0;
        }
    };

    let mut tried = 0;
    let mut current: Option<(EndpointId, Instant)> = None;
    while let Some(event) = events.next().await {
        match event {
            DownloadProgressItem::TryProvider { id, .. } => {
                tried += 1;
                current = Some((id, Instant::now()));
            }
            DownloadProgressItem::ProviderFailed { id, .. } => {
                warn!(hash = %hash, provider = %id, "provider download failed");
                state.download_stats.record_failure(&id.to_string()).await;
                current = None;
            }
            DownloadProgressItem::PartComplete { .. } => {
                if let Some((id, started)) = current.take() {
                    debug!(hash = %hash, provider = %id, "blob fetched from remote provider");
                    state
                        .download_stats
                        .record_success(&id.to_string(), started.elapsed())
                        .await;
                }
            }
            DownloadProgressItem::Error(e) => {
                warn!(hash = %hash, error = %e, "blob download aborted");
            }
            _ => {}
        }
    }
    tried
}
