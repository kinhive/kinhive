//! A read-mirror cycle whose plan cannot fit on disk fails once, up front,
//! instead of one `ContentFetchFailed` conflict per file with the rest of the
//! plan still attempted.
//!
//! The preflight reads the plan's byte total from its `meta:file:` entries and
//! compares it with the free space on the data dir and the mirror root before
//! the first blob is fetched. A declared size larger than the volume is the only
//! lever a test has without a mount of its own, so the failing case declares one
//! and asserts the cycle refused before touching the store or the destination.

mod common;

use std::time::Duration;

use anyhow::Result;
use bytes::Bytes;
use common::support::wait_until;
use common::test_download_cluster::TestDownloadCluster;
use iroh_docs::api::protocol::{AddrInfoOptions, ShareMode};
use iroh_docs::store::Query;

use kinhive_backend::domain::trust_reducer::TrustCaps;
use kinhive_backend::handlers::join_pipeline::joined_space_policy;
use kinhive_backend::services::share_service::sync_read_mirror_once;

/// One petabyte: larger than any volume this test runs on, so a plan that
/// declares it cannot fit.
const UNFITTABLE_SIZE: u64 = 1024 * 1024 * 1024 * 1024 * 1024;

fn sync_only_caps() -> TrustCaps {
    TrustCaps {
        can_discover: true,
        can_sync_from: true,
    }
}

/// Join `space` on `joiner` with the joined-space download policy and wait for
/// the doc entries the cycle reads before it plans.
async fn join_replica(
    cluster: &TestDownloadCluster,
    owner_idx: usize,
    joiner_idx: usize,
    space: &str,
    keys: &[&str],
) -> Result<iroh_docs::api::Doc> {
    let owner = cluster.node(owner_idx);
    let joiner = cluster.node(joiner_idx);
    let doc = owner
        .state
        .docs
        .open(space.parse()?)
        .await?
        .ok_or_else(|| anyhow::anyhow!("the owner's space must exist"))?;
    let ticket = doc
        .share(ShareMode::Read, AddrInfoOptions::RelayAndAddresses)
        .await?;
    let replica = joiner
        .state
        .docs
        .import_namespace(ticket.capability)
        .await?;
    replica.set_download_policy(joined_space_policy()).await?;
    replica.start_sync(ticket.nodes).await?;

    let keys: Vec<String> = keys.iter().map(|key| (*key).to_string()).collect();
    wait_until(
        Duration::from_secs(20),
        Duration::from_millis(50),
        || async {
            for key in &keys {
                let entry = replica
                    .get_one(Query::single_latest_per_key().key_exact(key))
                    .await?;
                if entry.is_none() {
                    return Ok(false);
                }
            }
            Ok(true)
        },
    )
    .await?;
    Ok(replica)
}

/// Wait until the replica resolves `path`'s declared size.
///
/// A doc entry replicates before its `meta:file:` blob is fetched, and the cycle
/// reads the size from the blob. Waiting for the entry alone runs the plan
/// against an empty size map, which measures nothing and passes for the wrong
/// reason under load.
async fn wait_for_meta_size(
    cluster: &TestDownloadCluster,
    joiner_idx: usize,
    replica: &iroh_docs::api::Doc,
    path: &str,
    size: u64,
) -> Result<()> {
    let blobs = cluster.node(joiner_idx).state.blobs.clone();
    let path = path.to_string();
    wait_until(
        Duration::from_secs(30),
        Duration::from_millis(50),
        || async {
            let sizes =
                kinhive_backend::services::share_service::fetch_meta_sizes(replica, &blobs).await;
            Ok(sizes.get(&path).copied() == Some(size))
        },
    )
    .await
}

/// A plan that cannot fit fails before the first fetch: the store gains no
/// blob, the mirror root gains no file and no temporary file, and no per-file
/// conflict is recorded.
///
/// Spec: specs/sync-reconciliation.md § "Disk Preflight" [SYNC-011]
#[tokio::test(flavor = "multi_thread")]
async fn a_cycle_whose_plan_cannot_fit_fails_before_fetching() -> Result<()> {
    let cluster = TestDownloadCluster::start(2).await?;
    let owner = cluster.node(1);
    let joiner = cluster.node(0);

    let doc = owner.state.docs.create().await?;
    let space = doc.id().to_string();
    let author = owner.state.docs.author_default().await?;

    let payload = Bytes::from_static(b"the bytes are small; the declared size is not");
    let meta = Bytes::from(format!("{{\"size\":{UNFITTABLE_SIZE}}}"));
    // Both blobs are ingested for the joiner: the meta blob stages under the
    // joined-space policy, and the payload is what the cycle would fetch if the
    // preflight let it through.
    let meta_hash = cluster.ingest_blob_for(1, 0, &space, meta).await?;
    let hash = cluster
        .ingest_blob_for(1, 0, &space, payload.clone())
        .await?;
    cluster.grant_trust(1, 0, &space, sync_only_caps()).await?;

    doc.set_hash(author, "meta:file:huge.bin", meta_hash, 1)
        .await?;
    doc.set_hash(author, "file:huge.bin", hash, 1).await?;

    let replica = join_replica(
        &cluster,
        1,
        0,
        &space,
        &["meta:file:huge.bin", "file:huge.bin"],
    )
    .await?;
    wait_for_meta_size(&cluster, 0, &replica, "huge.bin", UNFITTABLE_SIZE).await?;

    let root = tempfile::tempdir()?;
    let error = sync_read_mirror_once(
        &joiner.state,
        kinhive_backend::space_id_from_namespace(replica.id()),
        root.path().to_path_buf(),
    )
    .await
    .expect_err("a plan of one petabyte cannot fit on any volume this test runs on");

    let message = format!("{error:#}");
    assert!(
        message.contains("disk preflight failed"),
        "the failure must be the preflight, not a fetch: {message}"
    );
    // Both copies of the plan are real files on one pool, so the requirement is
    // twice the plan total.
    let required = UNFITTABLE_SIZE.saturating_mul(2);
    assert!(
        message.contains(&required.to_string()),
        "the error must name the required bytes ({required}): {message}"
    );
    assert!(
        message.contains("available"),
        "the error must name the available bytes: {message}"
    );

    assert!(
        !joiner.state.blobs.blobs().has(hash).await?,
        "a cycle that fails the preflight must not fetch the blob"
    );
    assert!(
        joiner
            .state
            .mirror_state
            .list_active_conflicts(&space)
            .await?
            .is_empty(),
        "the preflight must fail the cycle once instead of recording a conflict per file"
    );

    let entries: Vec<String> = std::fs::read_dir(root.path())?
        .map(|entry| entry.map(|entry| entry.file_name().to_string_lossy().into_owned()))
        .collect::<std::io::Result<_>>()?;
    assert!(
        entries.is_empty(),
        "a cycle that fails the preflight must leave no destination file and no temporary file: {entries:?}"
    );

    cluster.close().await;
    Ok(())
}

/// A planned path with no `meta:file:` size entry leaves the total a lower bound
/// and the cycle proceeds: the file is fetched and mirrored.
///
/// Spec: specs/sync-reconciliation.md § "Disk Preflight" [SYNC-011]
#[tokio::test(flavor = "multi_thread")]
async fn a_cycle_with_an_unknown_size_still_mirrors() -> Result<()> {
    let cluster = TestDownloadCluster::start(2).await?;
    let owner = cluster.node(1);
    let joiner = cluster.node(0);

    let doc = owner.state.docs.create().await?;
    let space = doc.id().to_string();
    let author = owner.state.docs.author_default().await?;

    let payload = Bytes::from_static(b"published without a meta:file: size entry");
    let hash = cluster
        .ingest_blob_for(1, 0, &space, payload.clone())
        .await?;
    cluster.grant_trust(1, 0, &space, sync_only_caps()).await?;

    // The manifest entry is what the cycle plans from; the size entry the
    // preflight reads is deliberately absent.
    doc.set_hash(author, "file:unsized.bin", hash, 1).await?;

    let replica = join_replica(&cluster, 1, 0, &space, &["file:unsized.bin"]).await?;

    let root = tempfile::tempdir()?;
    sync_read_mirror_once(
        &joiner.state,
        kinhive_backend::space_id_from_namespace(replica.id()),
        root.path().to_path_buf(),
    )
    .await
    .expect("an unknown size must not fail the cycle");

    let applied = std::fs::read(root.path().join("unsized.bin"))?;
    assert_eq!(
        applied, payload,
        "the cycle must still fetch and mirror a file whose size is unknown"
    );

    cluster.close().await;
    Ok(())
}
