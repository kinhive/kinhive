//! End-to-end multi-peer integration tests for the download flow.
//!
//! Exercises the full `stage_blob_multi_source` path between real Iroh
//! endpoints on loopback.
//!
//! Spec: specs/sync-reconciliation.md § "Multi-Source Download"

mod common;

use std::time::Duration;

use anyhow::Result;
use bytes::Bytes;
use common::test_download_cluster::TestDownloadCluster;

use kinhive_backend::domain::trust_reducer::TrustCaps;
use kinhive_backend::sync::multi_source_download::stage_blob_multi_source;

const SPACE: &str = "space-multi-peer";

fn sync_only_caps() -> TrustCaps {
    TrustCaps {
        can_discover: true,
        can_sync_from: true,
    }
}

fn discover_only_caps() -> TrustCaps {
    TrustCaps {
        can_discover: true,
        can_sync_from: false,
    }
}

/// Spec: specs/sync-reconciliation.md § "Multi-Source Download" [SYNC-003]
///
/// Two peers hold the blob in their local stores and have granted the
/// consumer `can_sync_from` for SPACE. The consumer issues a multi-source
/// download against a content hash it does NOT have locally and must end
/// up with the bytes via real iroh-blobs transfer on loopback.
#[tokio::test(flavor = "multi_thread")]
async fn two_providers_one_consumer_downloads_real_bytes() -> Result<()> {
    let cluster = TestDownloadCluster::start(3).await?;
    // 0 = consumer, 1 + 2 = providers
    let payload = Bytes::from_static(b"multi-peer payload alpha");

    // Both providers grant sync_from to the consumer for SPACE.
    cluster.grant_trust(1, 0, SPACE, sync_only_caps()).await?;
    cluster.grant_trust(2, 0, SPACE, sync_only_caps()).await?;

    // Provider 1 holds the blob and is registered as a provider on the consumer.
    let hash = cluster
        .ingest_blob_for(1, 0, SPACE, payload.clone())
        .await?;
    // Provider 2 also holds the same blob.
    let hash2 = cluster
        .ingest_blob_for(2, 0, SPACE, payload.clone())
        .await?;
    assert_eq!(hash, hash2, "same payload must hash identically");

    let (staged, was_remote) =
        stage_blob_multi_source(&cluster.nodes[0].state, SPACE, &hash.to_string()).await?;
    assert_eq!(
        std::fs::read(staged.path()).expect("read staged"),
        payload.as_ref()
    );
    assert!(
        was_remote,
        "consumer had no local copy; must come from a peer"
    );

    cluster.close().await;
    Ok(())
}

/// Spec: specs/sync-reconciliation.md § "Multi-Source Download" [SYNC-003]
///
/// One of the providers is taken offline by closing its endpoint. The
/// consumer must still complete the download from the surviving providers.
#[tokio::test(flavor = "multi_thread")]
async fn failover_when_one_provider_is_down() -> Result<()> {
    let mut cluster = TestDownloadCluster::start(4).await?;
    // 0 = consumer, 1/2/3 = providers
    let payload = Bytes::from_static(b"failover payload");

    cluster.grant_trust(1, 0, SPACE, sync_only_caps()).await?;
    cluster.grant_trust(2, 0, SPACE, sync_only_caps()).await?;
    cluster.grant_trust(3, 0, SPACE, sync_only_caps()).await?;

    let hash = cluster
        .ingest_blob_for(1, 0, SPACE, payload.clone())
        .await?;
    let hash2 = cluster
        .ingest_blob_for(2, 0, SPACE, payload.clone())
        .await?;
    let hash3 = cluster
        .ingest_blob_for(3, 0, SPACE, payload.clone())
        .await?;
    assert_eq!(hash, hash2);
    assert_eq!(hash, hash3);

    // Take provider 3 down: pop it from the cluster and close it.
    let downed = cluster.nodes.remove(3);
    downed.close().await;
    // Give the OS a moment to drop the listening socket so any inflight
    // connection attempt sees a clean refusal rather than hanging.
    tokio::time::sleep(Duration::from_millis(150)).await;

    let (staged, was_remote) =
        stage_blob_multi_source(&cluster.nodes[0].state, SPACE, &hash.to_string()).await?;
    assert_eq!(
        std::fs::read(staged.path()).expect("read staged"),
        payload.as_ref()
    );
    assert!(was_remote);

    cluster.close().await;
    Ok(())
}

/// Spec: specs/sync-reconciliation.md § "Multi-Source Download" [SYNC-003]
///
/// Two peers both hold and are registered as providers for the same hash.
/// Only one of them granted the consumer `can_sync_from`. The other granted
/// only `can_discover`. The download must succeed from the trusted provider.
#[tokio::test(flavor = "multi_thread")]
async fn untrusted_provider_skipped_trusted_provider_succeeds() -> Result<()> {
    let cluster = TestDownloadCluster::start(3).await?;
    let payload = Bytes::from_static(b"trust-gated payload");

    // Provider 1 grants only discover \u2014 must be skipped by the trust filter.
    cluster
        .grant_trust(1, 0, SPACE, discover_only_caps())
        .await?;
    // Provider 2 grants sync_from \u2014 should serve the blob.
    cluster.grant_trust(2, 0, SPACE, sync_only_caps()).await?;

    let hash_a = cluster
        .ingest_blob_for(1, 0, SPACE, payload.clone())
        .await?;
    let hash_b = cluster
        .ingest_blob_for(2, 0, SPACE, payload.clone())
        .await?;
    assert_eq!(hash_a, hash_b);

    let (staged, was_remote) =
        stage_blob_multi_source(&cluster.nodes[0].state, SPACE, &hash_a.to_string()).await?;
    assert_eq!(
        std::fs::read(staged.path()).expect("read staged"),
        payload.as_ref()
    );
    assert!(was_remote);

    cluster.close().await;
    Ok(())
}
