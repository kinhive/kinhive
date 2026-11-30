//! A read-mirror cycle that cannot fetch one blob still applies the rest, and
//! the share reports the failure instead of a mirror that silently stays empty.
//!
//! The cycle used to propagate the first fetch failure out of
//! `sync_read_mirror_once`, so nothing was applied; the loop then set `error`,
//! which the next tick overwrote with `applying-plan` before doing any work.
//! A sampler saw `applying-plan` with `processedItems: 0` forever.
//!
//! Spec: specs/sync-reconciliation.md § "Conflict Recording"

mod common;

use std::time::Duration;

use anyhow::Result;
use bytes::Bytes;
use common::support::wait_until;
use common::test_download_cluster::TestDownloadCluster;
use iroh_docs::api::protocol::{AddrInfoOptions, ShareMode};
use iroh_docs::store::Query;

use kinhive_backend::api_types::SyncPhase;
use kinhive_backend::domain::trust_reducer::TrustCaps;
use kinhive_backend::handlers::join_pipeline::joined_space_policy;
use kinhive_backend::mirror_state::ConflictKind;
use kinhive_backend::services::share_service::sync_read_mirror_once;

const _SPACE: &str = "space-cycle-fetch-failure";

fn sync_only_caps() -> TrustCaps {
    TrustCaps {
        can_discover: true,
        can_sync_from: true,
    }
}

/// Two shared files, one of whose blobs no provider can serve: the fetchable
/// file is materialized, the other is recorded as a conflict, and the share
/// reports `error` rather than a completed mirror.
///
/// Spec: specs/sync-reconciliation.md § "Multi-Source Download" [SYNC-008]
#[tokio::test(flavor = "multi_thread")]
async fn a_cycle_that_cannot_fetch_a_blob_records_it_and_keeps_the_rest() -> Result<()> {
    let cluster = TestDownloadCluster::start(2).await?;
    let owner = cluster.node(1);
    let joiner = cluster.node(0);

    let doc = owner.state.docs.create().await?;
    let space = doc.id().to_string();
    let author = owner.state.docs.author_default().await?;

    // The fetchable file: its blob is ingested for the joiner, so the registry
    // knows the owner holds it and the blob gate allows the read.
    let good = Bytes::from_static(b"this file is reachable");
    cluster.ingest_blob_for(1, 0, &space, good.clone()).await?;

    // The unfetchable file: the entry names a hash no peer holds, so every
    // provider that is asked answers "I do not have this blob" and no fetch can
    // succeed.
    let orphan = Bytes::from_static(b"this file has no provider");
    let orphan_hash = iroh_blobs::Hash::new(orphan.clone());
    owner
        .state
        .blob_share_index
        .register(orphan_hash, &space)
        .await;

    cluster.grant_trust(1, 0, &space, sync_only_caps()).await?;

    doc.set_bytes(
        author,
        "meta:file:good.txt",
        Bytes::from_static(b"{\"size\":23}"),
    )
    .await?;
    doc.set_bytes(author, "file:good.txt", good.clone()).await?;
    doc.set_bytes(
        author,
        "meta:file:orphan.txt",
        Bytes::from_static(b"{\"size\":26}"),
    )
    .await?;
    doc.set_hash(author, "file:orphan.txt", orphan_hash, orphan.len() as u64)
        .await?;

    // Import the replica with the joined-space policy, exactly as a join does.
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

    // Wait for the metadata the cycle reads before it plans.
    wait_until(
        Duration::from_secs(20),
        Duration::from_millis(50),
        || async {
            let entry = replica
                .get_one(Query::single_latest_per_key().key_exact("meta:file:good.txt"))
                .await?;
            Ok(entry.is_some())
        },
    )
    .await?;

    let root = tempfile::tempdir()?;
    sync_read_mirror_once(
        &joiner.state,
        kinhive_backend::space_id_from_namespace(replica.id()),
        root.path().to_path_buf(),
    )
    .await?;

    let progress = joiner
        .state
        .read_sync
        .get_progress(&space)
        .await
        .expect("the cycle must report progress for the share");
    assert!(
        progress.is_error,
        "a cycle that could not fetch a blob must report the failure: {progress:?}"
    );
    assert_eq!(progress.phase, SyncPhase::Error);
    assert!(
        progress.message.contains("could not be fetched"),
        "the failure message must say what happened: {}",
        progress.message
    );
    assert!(
        progress.message.contains("orphan.txt"),
        "the failure message must name the first missing path: {}",
        progress.message
    );

    // The reachable file was applied even though the other one failed.
    let applied = std::fs::read(root.path().join("good.txt"))?;
    assert_eq!(applied, good, "the fetchable file must be materialized");
    assert!(
        !root.path().join("orphan.txt").exists(),
        "a file whose blob was never fetched must not be written"
    );

    // The missing blob is recorded against its path, so the UI can show it.
    let conflicts = joiner
        .state
        .mirror_state
        .list_active_conflicts(&space)
        .await?;
    assert!(
        conflicts
            .iter()
            .any(|c| c.relative_path == "orphan.txt" && c.kind == ConflictKind::ContentFetchFailed),
        "the missing blob must be recorded as a content-fetch conflict: {conflicts:?}"
    );

    // A retry must not hide the failure behind a fresh `applying-plan`.
    joiner
        .state
        .read_sync
        .set_progress_unless_error(
            &space,
            SyncPhase::ApplyingPlan,
            0,
            Some(2),
            "Applying 2 planned filesystem operations".to_string(),
        )
        .await;
    let after_retry = joiner
        .state
        .read_sync
        .get_progress(&space)
        .await
        .expect("progress");
    assert!(
        after_retry.is_error,
        "the next cycle's phase reset must not overwrite the error: {after_retry:?}"
    );

    cluster.close().await;
    Ok(())
}
