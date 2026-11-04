//! End-to-end multi-peer integration tests for the download/announce flows.
//!
//! Exercises the full `get_bytes_multi_source` path between real Iroh
//! endpoints on loopback, plus the trust-gated content announcement flow.
//!
//! Spec: specs/sync-reconciliation.md § "Multi-Source Download"

mod common;

use std::time::Duration;

use anyhow::Result;
use bytes::Bytes;
use common::test_download_cluster::TestDownloadCluster;

use kinhive_backend::domain::trust_reducer::TrustCaps;
use kinhive_backend::protocol::content_announce::{ContentAnnouncement, announce_content_to_peer};
use kinhive_backend::sync::multi_source_download::get_bytes_multi_source;

const SPACE: &str = "space-multi-peer";

fn full_caps() -> TrustCaps {
    TrustCaps {
        can_discover: true,
        can_sync_from: true,
        can_announce_to: true,
    }
}

fn sync_only_caps() -> TrustCaps {
    TrustCaps {
        can_discover: true,
        can_sync_from: true,
        can_announce_to: false,
    }
}

fn discover_only_caps() -> TrustCaps {
    TrustCaps {
        can_discover: true,
        can_sync_from: false,
        can_announce_to: false,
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

    let (bytes, was_remote) =
        get_bytes_multi_source(&cluster.nodes[0].state, SPACE, &hash.to_string()).await?;
    assert_eq!(bytes.as_ref(), payload.as_ref());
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

    let (bytes, was_remote) =
        get_bytes_multi_source(&cluster.nodes[0].state, SPACE, &hash.to_string()).await?;
    assert_eq!(bytes.as_ref(), payload.as_ref());
    assert!(was_remote);

    cluster.close().await;
    Ok(())
}

/// Spec: specs/sync-reconciliation.md § "Multi-Source Download"
///
/// After the consumer downloads a blob from provider 1, it announces
/// availability for SPACE to peers it has granted `can_announce_to`. The
/// receiving peer's `ContentProviderRegistry` must record the consumer as a
/// provider for that hash.
#[tokio::test(flavor = "multi_thread")]
async fn announce_after_download_registers_consumer_as_provider() -> Result<()> {
    let cluster = TestDownloadCluster::start(3).await?;
    // 0 = consumer, 1 = source provider, 2 = announce listener.
    let payload = Bytes::from_static(b"announce after download");

    // Source provider grants consumer can_sync_from so the download succeeds.
    cluster.grant_trust(1, 0, SPACE, sync_only_caps()).await?;
    // Consumer grants peer 2 can_announce_to so it broadcasts to peer 2.
    cluster.grant_trust(0, 2, SPACE, full_caps()).await?;

    let hash = cluster
        .ingest_blob_for(1, 0, SPACE, payload.clone())
        .await?;

    // Drive the multi-source download.
    let (_bytes, was_remote) =
        get_bytes_multi_source(&cluster.nodes[0].state, SPACE, &hash.to_string()).await?;
    assert!(was_remote);

    // Manually trigger the same announce path the read-sync pipeline would.
    // (Tests don't run the share_service reconcile loop; they call the
    // announce helper directly with the hash that was just downloaded.)
    // Use `announce_content_to_peer` directly so we can `await` the per-peer
    // QUIC stream to completion before asserting registration. The
    // production helper spawns fire-and-forget tasks, which under parallel
    // test load can still be in-flight when the assertion polls.
    let targets = kinhive_backend::protocol::content_announce::eligible_announce_targets(
        &cluster.nodes[0].state,
        SPACE,
    )
    .await?;
    let announcement = kinhive_backend::protocol::content_announce::ContentAnnouncement {
        space_id: SPACE.to_string(),
        content_hashes: vec![hash.to_string()],
    };
    for target in &targets {
        let node_id: iroh::EndpointId = target.parse().expect("valid endpoint id");
        let addr = iroh::EndpointAddr::from(node_id);
        kinhive_backend::protocol::content_announce::announce_content_to_peer(
            &cluster.nodes[0].state.endpoint,
            addr,
            &announcement,
        )
        .await?;
    }

    // The announcement is fire-and-forget over a separate ALPN connection;
    // poll peer 2's content_providers registry until the consumer appears.
    let consumer_id = cluster.nodes[0].node_id();
    let hash_str = hash.to_string();
    let listener_state = cluster.nodes[2].state.clone();
    let started = std::time::Instant::now();
    loop {
        let providers = listener_state
            .content_providers
            .providers_for(SPACE, &hash_str)
            .await;
        if providers.contains(&consumer_id) {
            break;
        }
        if started.elapsed() > Duration::from_secs(20) {
            panic!("announce target never registered consumer as provider; current: {providers:?}");
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    cluster.close().await;
    Ok(())
}

/// Spec: specs/sync-reconciliation.md § "Multi-Source Download" [FETCH-003]
///
/// The receiving side drops an announcement for a Space it holds no grant in,
/// so a peer cannot seed the registry with foreign Spaces. Once the receiver
/// holds a grant for that Space the same announcement registers.
#[tokio::test(flavor = "multi_thread")]
async fn announcement_for_unjoined_space_is_ignored() -> Result<()> {
    let cluster = TestDownloadCluster::start(2).await?;
    // 0 = announcer, 1 = receiver that holds no grant in SPACE.
    let hash = "ab".repeat(32);
    let announcer = cluster.nodes[0].state.clone();
    let receiver = cluster.nodes[1].state.clone();
    let receiver_addr = iroh::EndpointAddr::from(receiver.our_node_id.parse::<iroh::EndpointId>()?);
    let announcement = ContentAnnouncement {
        space_id: SPACE.to_string(),
        content_hashes: vec![hash.clone()],
    };

    announce_content_to_peer(&announcer.endpoint, receiver_addr.clone(), &announcement).await?;
    assert!(
        receiver
            .content_providers
            .providers_for(SPACE, &hash)
            .await
            .is_empty(),
        "an announcement for a Space the receiver holds no grant in must not register a provider"
    );

    // The gate is live, not a dead path: with a Space grant the same
    // announcement registers the announcer.
    cluster.grant_trust(0, 1, SPACE, sync_only_caps()).await?;
    announce_content_to_peer(&announcer.endpoint, receiver_addr, &announcement).await?;
    assert_eq!(
        receiver.content_providers.providers_for(SPACE, &hash).await,
        vec![announcer.our_node_id.clone()],
        "a receiver holding a grant for the Space must register the announcer"
    );

    cluster.close().await;
    Ok(())
}

/// Spec: specs/sync-reconciliation.md § "Multi-Source Download" [FETCH-003]
///
/// A wildcard grant does not admit the receiver to a Space's announcements
/// either: only a grant that names the Space counts.
#[tokio::test(flavor = "multi_thread")]
async fn wildcard_grant_does_not_admit_foreign_announcements() -> Result<()> {
    let cluster = TestDownloadCluster::start(2).await?;
    cluster
        .grant_trust(
            0,
            1,
            kinhive_backend::domain::trust_reducer::WILDCARD_SPACE,
            full_caps(),
        )
        .await?;

    let hash = "cd".repeat(32);
    let announcer = cluster.nodes[0].state.clone();
    let receiver = cluster.nodes[1].state.clone();
    let announcement = ContentAnnouncement {
        space_id: SPACE.to_string(),
        content_hashes: vec![hash.clone()],
    };
    let receiver_addr = iroh::EndpointAddr::from(receiver.our_node_id.parse::<iroh::EndpointId>()?);
    announce_content_to_peer(&announcer.endpoint, receiver_addr, &announcement).await?;

    assert!(
        receiver
            .content_providers
            .providers_for(SPACE, &hash)
            .await
            .is_empty(),
        "a wildcard grant must not admit the receiver to a Space it holds no grant in"
    );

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

    let (bytes, was_remote) =
        get_bytes_multi_source(&cluster.nodes[0].state, SPACE, &hash_a.to_string()).await?;
    assert_eq!(bytes.as_ref(), payload.as_ref());
    assert!(was_remote);

    cluster.close().await;
    Ok(())
}
