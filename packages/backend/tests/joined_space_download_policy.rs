//! Content delivery on joined spaces belongs to read-sync, not iroh-docs.
//!
//! A joined replica carries the `joined_space_policy()` download policy:
//! `meta:` entries keep staging while the replica syncs, file content is
//! never fetched by the docs downloader and arrives only through the
//! registry-backed fetcher.

mod common;

use std::time::Duration;

use anyhow::Result;
use bytes::Bytes;
use common::peer_auth::cross_whitelist;
use common::share_ticket_flow::{create_share, join_share_raw};
use common::support::TestNode;
use common::test_download_cluster::TestDownloadCluster;
use common::ticket_string_helper::generate_ticket;
use http::StatusCode;
use iroh_docs::api::protocol::{AddrInfoOptions, ShareMode};

use kinhive_backend::domain::trust_reducer::TrustCaps;
use kinhive_backend::handlers::join_pipeline::joined_space_policy;
use kinhive_backend::sync::multi_source_download::stage_blob_multi_source;

async fn staged(node: &common::test_download_cluster::ClusterNode, hash: iroh_blobs::Hash) -> bool {
    node.state.blobs.get_bytes(hash).await.is_ok()
}

/// Spec: specs/sync-reconciliation.md § "Multi-Source Download" [SYNC-002]
///
/// Under the joined-space policy the metadata blob stages during replica
/// sync while the file blob does not; the registry-backed fetch then
/// delivers it from the owner.
#[tokio::test(flavor = "multi_thread")]
async fn joined_space_policy_stages_metadata_but_not_file_content() -> Result<()> {
    let cluster = TestDownloadCluster::start(2).await?;
    let owner = cluster.node(1);
    let joiner = cluster.node(0);

    let doc = owner.state.docs.create().await?;
    let space = doc.id().to_string();
    let author = owner.state.docs.author_default().await?;
    let meta = Bytes::from_static(b"{\"size\":131072}");
    let payload = Bytes::from(vec![3u8; 128 * 1024]);
    let meta_hash = cluster.ingest_blob_for(1, 0, &space, meta.clone()).await?;
    let file_hash = cluster
        .ingest_blob_for(1, 0, &space, payload.clone())
        .await?;
    cluster
        .grant_trust(
            1,
            0,
            &space,
            TrustCaps {
                can_discover: true,
                can_sync_from: true,
            },
        )
        .await?;
    doc.set_bytes(author, "meta:file:a.bin", meta).await?;
    doc.set_bytes(author, "file:a.bin", payload.clone()).await?;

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

    common::support::wait_until(
        Duration::from_secs(20),
        Duration::from_millis(50),
        || async { Ok(staged(joiner, meta_hash).await) },
    )
    .await?;
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert!(
        !staged(joiner, file_hash).await,
        "the docs downloader must not stage file content on a joined space"
    );

    let (staged, was_remote) =
        stage_blob_multi_source(&joiner.state, &space, &file_hash.to_string()).await?;
    assert_eq!(std::fs::read(staged.path()).expect("read staged"), payload);
    assert!(was_remote, "the file content must cross the network");
    let stats = joiner
        .state
        .download_stats
        .stats_for(&owner.node_id())
        .await
        .expect("the owner served the file");
    assert_eq!(stats.successes, 1);

    cluster.close().await;
    Ok(())
}

/// Spec: specs/sync-reconciliation.md § "Multi-Source Download" [SYNC-002]
///
/// Redeeming an invite leaves the joined replica on the joined-space policy,
/// and a restart keeps it there.
#[tokio::test(flavor = "multi_thread")]
async fn redeemed_space_carries_the_joined_space_policy() -> Result<()> {
    let owner = TestNode::start().await?;
    let joiner = TestNode::start().await?;
    cross_whitelist(&owner, &joiner);
    let root = tempfile::tempdir()?;

    let share = create_share(&owner, "policy", None).await?;
    let share_id = share["id"].as_str().expect("share id").to_owned();
    let invite = generate_ticket(&owner, &share_id, "Read").await?;
    let (status, body) = join_share_raw(
        &joiner,
        &invite.ticket,
        &invite.entitlement_id,
        Some(root.path().to_str().expect("utf-8")),
    )
    .await?;
    assert_eq!(status, StatusCode::OK, "{body}");

    let policy_of = |node: &TestNode| {
        let docs = node.state.docs.clone();
        let id = share_id.clone();
        async move {
            let doc = docs.open(id.parse()?).await?.expect("joined replica");
            anyhow::Ok(doc.get_download_policy().await?)
        }
    };
    assert_eq!(policy_of(&joiner).await?, joined_space_policy());

    let dir = joiner.close_returning_dir().await;
    let joiner = TestNode::start_in(dir).await?;
    assert_eq!(policy_of(&joiner).await?, joined_space_policy());

    owner.close().await;
    joiner.close().await;
    Ok(())
}
