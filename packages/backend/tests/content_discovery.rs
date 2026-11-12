//! Registry-backed content discovery for the share-path content fetcher.
//!
//! `RegistryDiscovery` feeds iroh-blobs' `Downloader` with the providers the
//! content-provider registry knows for a space, filtered to those that granted
//! `can_sync_from`. The fetch built on it records per-provider statistics for
//! the provider that served the blob.

mod common;

use anyhow::Result;
use bytes::Bytes;
use common::test_download_cluster::TestDownloadCluster;
use futures::StreamExt;
use iroh_blobs::api::downloader::ContentDiscovery;

use kinhive_backend::domain::trust_reducer::TrustCaps;
use kinhive_backend::sync::content_discovery::RegistryDiscovery;
use kinhive_backend::sync::multi_source_download::stage_blob_multi_source;

const SPACE: &str = "space-content-discovery";

fn sync_only_caps() -> TrustCaps {
    TrustCaps {
        can_discover: true,
        can_sync_from: true,
    }
}

async fn discovered(
    discovery: &RegistryDiscovery,
    hash: iroh_blobs::Hash,
) -> Vec<iroh::EndpointId> {
    let request = iroh_blobs::HashAndFormat::raw(hash);
    discovery.find_providers(request).collect().await
}

/// Spec: specs/sync-reconciliation.md § "Multi-Source Download" [SYNC-003]
///
/// Two registered holders, only one granted `can_sync_from`: discovery yields
/// the trusted provider alone.
#[tokio::test(flavor = "multi_thread")]
async fn discovery_yields_only_providers_that_granted_sync_from() -> Result<()> {
    let cluster = TestDownloadCluster::start(3).await?;
    let payload = Bytes::from_static(b"discovery payload");
    cluster.grant_trust(1, 0, SPACE, sync_only_caps()).await?;
    let hash = cluster
        .ingest_blob_for(1, 0, SPACE, payload.clone())
        .await?;
    cluster.ingest_blob_for(2, 0, SPACE, payload).await?;

    let discovery = RegistryDiscovery::new(&cluster.node(0).state, SPACE);
    assert_eq!(
        discovered(&discovery, hash).await,
        vec![cluster.node(1).state.endpoint.id()],
        "only the provider that granted can_sync_from may be offered"
    );

    cluster.close().await;
    Ok(())
}

/// Spec: specs/sync-reconciliation.md § "Multi-Source Download" [SYNC-003]
///
/// Fail-closed: with only untrusted holders registered, discovery yields
/// nothing and the fetch fails with the untrusted-providers error.
#[tokio::test(flavor = "multi_thread")]
async fn discovery_yields_nothing_when_no_provider_is_trusted() -> Result<()> {
    let cluster = TestDownloadCluster::start(2).await?;
    let hash = cluster
        .ingest_blob_for(1, 0, SPACE, Bytes::from_static(b"untrusted only"))
        .await?;

    let discovery = RegistryDiscovery::new(&cluster.node(0).state, SPACE);
    assert!(discovered(&discovery, hash).await.is_empty());

    let err = stage_blob_multi_source(&cluster.node(0).state, SPACE, &hash.to_string())
        .await
        .expect_err("an untrusted-only registry must not fetch");
    assert!(
        err.to_string().contains("no trusted providers"),
        "unexpected error: {err}"
    );
    assert!(
        cluster.node(0).state.blobs.get_bytes(hash).await.is_err(),
        "nothing may be stored from an untrusted provider"
    );

    cluster.close().await;
    Ok(())
}

/// Spec: specs/sync-reconciliation.md § "Multi-Source Download" [SYNC-002]
///
/// The provider that served the blob is credited with a success; a registered
/// but untrusted holder gets no statistics at all.
#[tokio::test(flavor = "multi_thread")]
async fn fetch_attributes_success_to_the_serving_provider() -> Result<()> {
    let cluster = TestDownloadCluster::start(3).await?;
    let payload = Bytes::from(vec![5u8; 256 * 1024]);
    cluster.grant_trust(1, 0, SPACE, sync_only_caps()).await?;
    let hash = cluster
        .ingest_blob_for(1, 0, SPACE, payload.clone())
        .await?;
    cluster
        .ingest_blob_for(2, 0, SPACE, payload.clone())
        .await?;

    let consumer = &cluster.node(0).state;
    let (staged, was_remote) = stage_blob_multi_source(consumer, SPACE, &hash.to_string()).await?;
    assert_eq!(std::fs::read(staged.path()).expect("read staged"), payload);
    assert!(was_remote);

    let served = consumer
        .download_stats
        .stats_for(&cluster.node(1).node_id())
        .await
        .expect("the serving provider must have statistics");
    assert_eq!((served.successes, served.failures), (1, 0));
    assert!(
        consumer
            .download_stats
            .stats_for(&cluster.node(2).node_id())
            .await
            .is_none(),
        "an untrusted holder is never contacted"
    );

    cluster.close().await;
    Ok(())
}
