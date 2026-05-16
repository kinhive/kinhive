//! Multi-source blob retrieval.
//!
//! Attempts to fetch blob content from the local store first, falling back to
//! trusted remote providers discovered via the `ContentProviderRegistry`.
//! When multiple providers are available, downloads race concurrently (up to
//! a configurable concurrency limit) and the first success wins.

use std::str::FromStr;

use anyhow::{Context, Result};
use bytes::Bytes;
use tracing::{debug, warn};

use crate::AppState;

/// Maximum concurrent provider download attempts.
const MAX_CONCURRENT_DOWNLOADS: usize = 3;

/// Fetch blob bytes, trying local store first then remote providers.
///
/// 1. Check local blob store — if available, return immediately (no network).
/// 2. Query `ContentProviderRegistry` for providers of this hash in this space.
/// 3. Filter by directional trust: only peers who have granted us `can_sync_from`.
/// 4. Race concurrent downloads from trusted providers (first success wins).
/// 5. Announce new availability to trusted peers after successful download.
pub async fn get_bytes_multi_source(
    state: &AppState,
    share_id: &str,
    content_hash: &str,
) -> Result<Bytes> {
    let hash = iroh_blobs::Hash::from_str(content_hash)?;

    // 1. Try local store first — zero network cost.
    match state.blobs.get_bytes(hash).await {
        Ok(bytes) => {
            debug!(hash = %content_hash, "blob found in local store");
            return Ok(bytes);
        }
        Err(_) => {
            debug!(hash = %content_hash, "blob not in local store, trying remote providers");
        }
    }

    // 2. Query content provider registry.
    let all_providers = state
        .content_providers
        .providers_for(share_id, content_hash)
        .await;

    if all_providers.is_empty() {
        anyhow::bail!("no providers known for blob {content_hash} in space {share_id}");
    }

    // 3. Filter by trust: only peers who granted us can_sync_from for this space.
    let trusted_providers = filter_trusted_providers(state, share_id, &all_providers).await;

    if trusted_providers.is_empty() {
        anyhow::bail!(
            "no trusted providers for blob {content_hash} in space {share_id} \
             ({} providers known but none trusted)",
            all_providers.len()
        );
    }

    debug!(
        hash = %content_hash,
        space = %share_id,
        providers = trusted_providers.len(),
        "attempting multi-source download"
    );

    // 4. Race providers concurrently; first success wins.
    let result = race_providers(state, hash, &trusted_providers).await;

    match result {
        Ok(bytes) => {
            // 5. Announce our new availability to trusted peers (fire-and-forget).
            let state_clone = state.clone();
            let space = share_id.to_string();
            let hash_str = content_hash.to_string();
            tokio::spawn(async move {
                crate::protocol::content_announce::announce_content_to_peers(
                    &state_clone,
                    &space,
                    vec![hash_str],
                )
                .await;
            });

            Ok(bytes)
        }
        Err(e) => Err(e.context(format!(
            "all {} providers failed for blob {content_hash}",
            trusted_providers.len()
        ))),
    }
}

/// Filter providers by directional trust (`can_sync_from`).
async fn filter_trusted_providers(
    state: &AppState,
    share_id: &str,
    providers: &[String],
) -> Vec<String> {
    let our_node_id = &state.our_node_id;
    let mut trusted = Vec::new();

    for provider_id in providers {
        let stream_id = format!("trust:{provider_id}:{our_node_id}");
        match state.ticket_store.load_trust_state_cache(&stream_id).await {
            Ok(Some(cache_row)) => {
                if cache_row
                    .state
                    .grants
                    .get(share_id)
                    .is_some_and(|caps| caps.can_sync_from)
                {
                    trusted.push(provider_id.clone());
                } else {
                    debug!(
                        provider = %provider_id,
                        space = %share_id,
                        "provider lacks can_sync_from trust — skipping"
                    );
                }
            }
            Ok(None) => {
                // No trust state — include for backward compatibility with
                // the single-source model where the owner is always a provider.
                trusted.push(provider_id.clone());
            }
            Err(e) => {
                warn!(
                    provider = %provider_id,
                    error = %e,
                    "failed to check trust state — skipping provider"
                );
            }
        }
    }

    trusted
}

/// Race download attempts across multiple providers with bounded concurrency.
///
/// Spawns up to [`MAX_CONCURRENT_DOWNLOADS`] concurrent download tasks using a
/// `JoinSet`. Returns as soon as the first one succeeds; remaining tasks are
/// aborted by dropping the `JoinSet`.  When a task fails, the next queued
/// provider is started to maintain concurrency.
async fn race_providers(
    state: &AppState,
    hash: iroh_blobs::Hash,
    providers: &[String],
) -> Result<Bytes> {
    if providers.len() == 1 {
        // Fast path: skip concurrency machinery for single provider.
        return try_download_from_provider(state, hash, &providers[0]).await;
    }

    let mut join_set = tokio::task::JoinSet::new();
    let mut queued = providers.iter().cloned();

    // Seed the initial batch.
    for provider_id in queued.by_ref().take(MAX_CONCURRENT_DOWNLOADS) {
        let state = state.clone();
        join_set.spawn(async move {
            let result = try_download_from_provider(&state, hash, &provider_id).await;
            (provider_id, result)
        });
    }

    let mut last_error = None;

    while let Some(join_result) = join_set.join_next().await {
        match join_result {
            Ok((provider_id, Ok(bytes))) => {
                debug!(
                    hash = %hash,
                    provider = %provider_id,
                    "blob fetched from remote provider"
                );
                // Dropping join_set aborts remaining tasks.
                return Ok(bytes);
            }
            Ok((provider_id, Err(e))) => {
                warn!(
                    hash = %hash,
                    provider = %provider_id,
                    error = %e,
                    "provider download failed"
                );
                last_error = Some(e);

                // Backfill: start the next queued provider.
                if let Some(next_provider) = queued.next() {
                    let state = state.clone();
                    join_set.spawn(async move {
                        let result = try_download_from_provider(&state, hash, &next_provider).await;
                        (next_provider, result)
                    });
                }
            }
            Err(join_err) => {
                warn!(error = %join_err, "provider download task panicked");
                last_error = Some(anyhow::anyhow!("download task panicked: {join_err}"));
            }
        }
    }

    Err(last_error.unwrap_or_else(|| anyhow::anyhow!("no providers attempted")))
}

/// Attempt to download a blob from a specific remote provider.
///
/// Uses iroh-blobs `Remote` API to connect and fetch from the specific peer.
/// After a successful download the blob is stored locally, so we read it back
/// via `Store::get_bytes`.
async fn try_download_from_provider(
    state: &AppState,
    hash: iroh_blobs::Hash,
    provider_id: &str,
) -> Result<Bytes> {
    let node_id: iroh::EndpointId = provider_id.parse().context("invalid provider node ID")?;

    let addr = iroh::EndpointAddr::from(node_id);

    // Connect to the provider on the blobs ALPN.
    let conn = state
        .endpoint
        .connect(addr, iroh_blobs::ALPN)
        .await
        .context("connect to provider")?;

    // Use the Remote API to execute a GET request for a single blob.
    let remote = state.blobs.remote();
    let request = iroh_blobs::protocol::GetRequest::blob(hash);

    let progress = remote.execute_get(conn, request);
    progress.complete().await.context("download blob")?;

    // The blob is now in our local store — read it back.
    let bytes = state
        .blobs
        .get_bytes(hash)
        .await
        .context("read downloaded blob from local store")?;

    Ok(bytes)
}
