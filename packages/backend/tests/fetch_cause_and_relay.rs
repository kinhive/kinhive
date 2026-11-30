//! The share-path fetcher reports why a provider failed, and a fetch that
//! crosses a relay succeeds.
//!
//! A joined Space fetches file content through `fetch_blob_multi_source`, which
//! used to hand the blob to iroh-blobs' `Downloader`. That downloader collapses
//! every per-provider cause into its own terminal `Unable to download <hash>`,
//! so a joiner whose only path to the owner was a relay could report nothing
//! better than that bare string — and the connection pool it dialled through
//! gave up after one second, which a relay handshake routinely exceeds.

mod common;

use std::time::Duration;

use anyhow::Result;
use bytes::Bytes;
use common::test_download_cluster::{NodeTransport, TestDownloadCluster};

use kinhive_backend::domain::trust_reducer::TrustCaps;
use kinhive_backend::sync::multi_source_download::{ContentFetcher, fetch_blob_multi_source};

const SPACE: &str = "space-fetch-cause";

fn sync_only_caps() -> TrustCaps {
    TrustCaps {
        can_discover: true,
        can_sync_from: true,
    }
}

async fn relay_only_cluster(n: usize) -> Result<TestDownloadCluster> {
    let (relay_map, _relay_url, relay_guard) = iroh::test_utils::run_relay_server()
        .await
        .map_err(|e| anyhow::anyhow!("relay server: {e}"))?;
    // The guard stops the relay server; leaking it keeps the relay alive for the
    // whole test process, which is what the cluster's nodes need.
    std::mem::forget(relay_guard);
    TestDownloadCluster::start_with(n, NodeTransport::RelayOnly { relay_map }).await
}

/// A provider that refuses the request is named, with the class of refusal, in
/// the error the caller sees.
///
/// The provider holds the blob and is registered for the space, but its blob
/// gate no longer references the hash, so it answers `permission denied`. The
/// error must carry that class and the provider's id — the downloader's
/// terminal error names neither.
///
/// Spec: specs/sync-reconciliation.md § "Multi-Source Download" [SYNC-006]
#[tokio::test(flavor = "multi_thread")]
async fn a_denied_fetch_names_the_provider_and_the_failure_class() -> Result<()> {
    let cluster = TestDownloadCluster::start(2).await?;
    let payload = Bytes::from_static(b"denied payload");
    let hash = cluster.ingest_blob_for(1, 0, SPACE, payload).await?;
    cluster.grant_trust(1, 0, SPACE, sync_only_caps()).await?;

    // Empty the provider's blob-auth index: the blob is still in its store and
    // the consumer still holds a grant, but no share references the hash any
    // more, so the gate denies the request.
    cluster
        .node(1)
        .state
        .blob_share_index
        .replace_share(SPACE, &[])
        .await;

    let err = fetch_blob_multi_source(&cluster.node(0).state, SPACE, &hash.to_string())
        .await
        .expect_err("a provider that refuses the request must not serve the blob");
    let message = format!("{err:#}");
    let provider = cluster.node(1).node_id();
    assert!(
        message.contains(&provider),
        "the error must name the provider that refused: {message}"
    );
    assert!(
        message.contains("permission denied"),
        "the error must name the failure class: {message}"
    );

    cluster.close().await;
    Ok(())
}

/// A provider that cannot be reached at all is reported as a connect failure,
/// named by provider id.
///
/// Spec: specs/sync-reconciliation.md § "Multi-Source Download" [SYNC-006]
#[tokio::test(flavor = "multi_thread")]
async fn an_unreachable_provider_is_reported_as_a_connect_failure() -> Result<()> {
    let cluster = TestDownloadCluster::start(2).await?;
    let payload = Bytes::from_static(b"unreachable payload");
    // Only the absent provider holds the blob: no reachable endpoint can serve
    // it, so the fetch has nothing to fall back to.
    let hash = cluster.ingest_blob(1, payload).await?;

    // Register a provider that no endpoint answers for: a well-formed node id
    // with no address anywhere.
    let absent = iroh::SecretKey::from_bytes(&[9u8; 32]).public().to_string();
    cluster
        .node(0)
        .state
        .content_providers
        .register(SPACE, &hash.to_string(), &absent)
        .await;
    cluster.grant_trust_from_absent(&absent, SPACE).await?;

    let err = fetch_blob_multi_source(&cluster.node(0).state, SPACE, &hash.to_string())
        .await
        .expect_err("a provider with no reachable endpoint cannot serve the blob");
    let message = format!("{err:#}");
    assert!(
        message.contains(&absent),
        "the error must name the provider that could not be reached: {message}"
    );
    assert!(
        message.contains("connect"),
        "the error must name the connect failure class: {message}"
    );

    cluster.close().await;
    Ok(())
}

/// A blob served over a relay reaches the consumer.
///
/// Both endpoints clear their IP transports, so the relay server is the only
/// path between them — the shape of a joiner on a different network.
///
/// Spec: specs/sync-reconciliation.md § "Multi-Source Download" [SYNC-007]
#[tokio::test(flavor = "multi_thread")]
async fn a_blob_crosses_a_relay_only_path() -> Result<()> {
    let cluster = relay_only_cluster(2).await?;
    let payload = Bytes::from(vec![7u8; 64 * 1024]);
    let hash = cluster
        .ingest_blob_for(1, 0, SPACE, payload.clone())
        .await?;
    cluster.grant_trust(1, 0, SPACE, sync_only_caps()).await?;

    let (staged, was_remote) =
        fetch_blob_multi_source(&cluster.node(0).state, SPACE, &hash.to_string()).await?;
    assert_eq!(
        common::support::blob_content(staged).await,
        payload,
        "the relay path must deliver the blob"
    );
    assert!(was_remote, "the blob was not in the consumer's store");

    cluster.close().await;
    Ok(())
}

/// A dial that outlives the configured connect timeout is reported as
/// `connect-timeout`, named by provider id.
///
/// The timeout is a configuration value, and the class it produces is what an
/// operator reads: the pool's own `Timeout` used to be indistinguishable from
/// any other failed attempt.
///
/// Spec: specs/sync-reconciliation.md § "Multi-Source Download" [SYNC-006]
#[tokio::test(flavor = "multi_thread")]
async fn a_slow_dial_is_reported_as_a_connect_timeout() -> Result<()> {
    let cluster = relay_only_cluster(2).await?;
    let payload = Bytes::from_static(b"slow dial payload");
    let hash = cluster.ingest_blob_for(1, 0, SPACE, payload).await?;
    cluster.grant_trust(1, 0, SPACE, sync_only_caps()).await?;

    let consumer = &cluster.node(0).state;
    let impatient = kinhive_backend::config::AppConfig {
        provider_connect_timeout: Duration::from_millis(1),
        ..Default::default()
    };
    let fetcher = ContentFetcher::new(&consumer.endpoint, &impatient);
    let provider = cluster.node(1).state.endpoint.id();

    let failure = fetcher
        .fetch_from(&consumer.blobs, &consumer.download_stats, provider, hash)
        .await
        .expect_err("a one-millisecond dial cannot complete a relay handshake");
    assert_eq!(
        failure.class(),
        "connect-timeout",
        "the pool's timeout must be its own class: {failure}"
    );
    assert!(
        failure.to_string().contains("connect timeout"),
        "the message must say what happened: {failure}"
    );
    assert!(
        consumer.blobs.get_bytes(hash).await.is_err(),
        "a timed-out dial must not leave a partial blob behind"
    );

    cluster.close().await;
    Ok(())
}

/// A fetch that no provider completes leaves the share in `error`, and the
/// next cycle does not overwrite that phase.
///
/// The sync loop retries every interval; before the fix each retry reset the
/// phase to `applying-plan` before doing any work, so a sampler saw
/// `applying-plan` with `processedItems: 0` forever instead of the failure.
#[tokio::test]
async fn a_failed_cycle_stays_visible_across_retries() {
    use kinhive_backend::api_types::SyncPhase;

    let manager = kinhive_backend::sync::ReadSyncManager::new();
    let share = "share-error-visibility";

    manager
        .set_error(
            share,
            "1 of 3 shared file(s) could not be fetched".to_string(),
        )
        .await;
    manager
        .set_progress_unless_error(
            share,
            SyncPhase::ApplyingPlan,
            0,
            Some(3),
            "Applying 3 planned filesystem operations".to_string(),
        )
        .await;

    let progress = manager
        .get_progress(share)
        .await
        .expect("progress recorded");
    assert_eq!(
        progress.phase,
        SyncPhase::Error,
        "a retry must not hide the previous cycle's failure: {progress:?}"
    );
    assert!(progress.is_error);
    assert!(
        progress.message.contains("could not be fetched"),
        "the failure message must survive: {}",
        progress.message
    );

    // A cycle that gets as far as reporting real progress clears the error.
    manager
        .set_progress(
            share,
            SyncPhase::ApplyingPlan,
            2,
            Some(3),
            "Applying mirror updates".to_string(),
        )
        .await;
    let recovered = manager.get_progress(share).await.expect("progress");
    assert_eq!(recovered.phase, SyncPhase::ApplyingPlan);
    assert!(!recovered.is_error);
    assert_eq!(recovered.processed_items, 2);
}

/// The share-path fetch is bounded by the configured provider connect timeout,
/// not by a hardcoded one-second dial.
///
/// Spec: specs/sync-reconciliation.md § "Multi-Source Download" [SYNC-006]
#[test]
fn the_provider_connect_timeout_is_configurable() {
    let config = kinhive_backend::config::AppConfig::default();
    assert_eq!(
        config.provider_connect_timeout,
        Duration::from_secs(30),
        "a relay handshake takes longer than the one second the pool used to allow"
    );
    assert_eq!(config.content_fetch_timeout, Duration::from_secs(600));
}
