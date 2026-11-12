//! Removal releases storage: `POST /api/shareRemove` without `purge` drops the
//! Space's document, its projection rows and its blobs, while leaving the
//! user's own files alone. `purge: true` adds only the deletion of what a
//! joined Space materialized.

mod common;

use std::time::Duration;

use common::peer_auth::cross_whitelist;
use common::share_list_query::list_shares;
use common::share_ticket_flow::{create_share, join_share_raw};
use common::support::{TestNode, post_json, wait_until};
use common::ticket_string_helper::generate_ticket;
use http::StatusCode;
use iroh_docs::store::Query;
use tower::ServiceExt;

async fn remove(node: &TestNode, share_id: &str, purge: bool) -> anyhow::Result<StatusCode> {
    let resp = node
        .app
        .clone()
        .oneshot(post_json(
            "/api/shareRemove",
            serde_json::json!({ "shareId": share_id, "purge": purge }).to_string(),
        )?)
        .await?;
    Ok(resp.status())
}

async fn listed_ids(node: &TestNode) -> anyhow::Result<Vec<String>> {
    Ok(list_shares(node)
        .await?
        .as_array()
        .expect("sharesList must be an array")
        .iter()
        .filter_map(|share| share["id"].as_str().map(str::to_owned))
        .collect())
}

async fn doc_is_known(node: &TestNode, share_id: &str) -> anyhow::Result<bool> {
    let doc_id = share_id.parse::<iroh_docs::NamespaceId>()?;
    Ok(matches!(node.state.docs.open(doc_id).await, Ok(Some(_))))
}

/// Content hashes the Space's document records, keyed by relative path.
async fn file_hashes(
    node: &TestNode,
    share_id: &str,
) -> anyhow::Result<std::collections::BTreeMap<String, iroh_blobs::Hash>> {
    use futures_util::StreamExt;

    let doc_id = share_id.parse::<iroh_docs::NamespaceId>()?;
    let doc = node
        .state
        .docs
        .open(doc_id)
        .await?
        .ok_or_else(|| anyhow::anyhow!("share {share_id} has no local document"))?;
    let mut hashes = std::collections::BTreeMap::new();
    let stream = doc.get_many(Query::single_latest_per_key()).await?;
    tokio::pin!(stream);
    while let Some(entry) = stream.next().await {
        let entry = entry?;
        if let Some(rel) = kinhive_backend::doc_keys::file_key_payload(entry.key()) {
            hashes.insert(std::str::from_utf8(rel)?.to_owned(), entry.content_hash());
        }
    }
    Ok(hashes)
}

async fn wait_for_file_entry(node: &TestNode, share_id: &str, rel: &str) -> anyhow::Result<()> {
    wait_until(
        Duration::from_secs(30),
        Duration::from_millis(250),
        || async {
            Ok(file_hashes(node, share_id)
                .await
                .map(|hashes| hashes.contains_key(rel))
                .unwrap_or(false))
        },
    )
    .await
}

async fn blob_present(node: &TestNode, hash: iroh_blobs::Hash) -> anyhow::Result<bool> {
    Ok(node.state.blobs.blobs().has(hash).await?)
}

/// Waits until no staged reclamation is left for this node.
async fn wait_for_reclamation(node: &TestNode) -> anyhow::Result<()> {
    wait_until(
        Duration::from_secs(90),
        Duration::from_millis(250),
        || async {
            Ok(node
                .state
                .mirror_state
                .list_pending_reclaim_shares()
                .await?
                .is_empty())
        },
    )
    .await
}

/// Spec: specs/space-identity.md § "Space Removal" [SPACE-011]
/// Spec: specs/space-identity.md § "Space Purge" [SPACE-009]
#[tokio::test(flavor = "multi_thread")]
async fn removal_releases_an_owned_space_storage_and_keeps_its_source() -> anyhow::Result<()> {
    let node = TestNode::start().await?;
    let root = tempfile::tempdir()?;
    let share = create_share(
        &node,
        "removal-reclaims",
        Some(root.path().to_str().unwrap()),
    )
    .await?;
    let share_id = share["id"].as_str().unwrap().to_owned();

    let content = vec![0x3Bu8; 256 * 1024];
    tokio::fs::write(root.path().join("payload.bin"), &content).await?;
    wait_for_file_entry(&node, &share_id, "payload.bin").await?;
    let hash = file_hashes(&node, &share_id).await?["payload.bin"];
    assert!(blob_present(&node, hash).await?);

    assert_eq!(remove(&node, &share_id, false).await?, StatusCode::OK);
    wait_for_reclamation(&node).await?;

    assert!(
        !doc_is_known(&node, &share_id).await?,
        "removal must drop the Space's document from the node's store"
    );
    assert!(
        node.state
            .mirror_state
            .list_referenced_hashes(&share_id)
            .await?
            .is_empty(),
        "removal must delete the Space's projection rows"
    );
    assert!(
        !blob_present(&node, hash).await?,
        "removal must reclaim the Space's blob bytes"
    );
    assert!(
        root.path().join("payload.bin").exists(),
        "removal must not touch an owned Space's source directory"
    );

    node.close().await;
    Ok(())
}

/// Spec: specs/space-identity.md § "Space Removal" [SPACE-011]
/// Spec: specs/space-identity.md § "Space Purge" [SPACE-005]
#[tokio::test(flavor = "multi_thread")]
async fn removal_keeps_a_joined_space_materialized_files() -> anyhow::Result<()> {
    let node_a = TestNode::start().await?;
    let root_a = tempfile::tempdir()?;
    let node_b = TestNode::start().await?;
    cross_whitelist(&node_a, &node_b);
    let root_b = tempfile::tempdir()?;

    let share = create_share(
        &node_a,
        "removal-joiner",
        Some(root_a.path().to_str().unwrap()),
    )
    .await?;
    let share_id = share["id"].as_str().unwrap().to_owned();
    tokio::fs::write(root_a.path().join("shared.bin"), vec![0x6Du8; 192 * 1024]).await?;
    wait_for_file_entry(&node_a, &share_id, "shared.bin").await?;

    let ticket = generate_ticket(&node_a, &share_id, "Read").await?;
    let (status, body) = join_share_raw(
        &node_b,
        &ticket.ticket,
        &ticket.entitlement_id,
        Some(root_b.path().to_str().unwrap()),
    )
    .await?;
    assert_eq!(status, StatusCode::OK, "join must succeed: {body}");
    wait_until(Duration::from_secs(45), Duration::from_secs(1), || {
        let path = root_b.path().join("shared.bin");
        async move { Ok(path.exists()) }
    })
    .await
    .map_err(|_| anyhow::anyhow!("initial sync did not converge before removal"))?;

    let hash = file_hashes(&node_b, &share_id).await?["shared.bin"];
    assert!(blob_present(&node_b, hash).await?);

    assert_eq!(remove(&node_b, &share_id, false).await?, StatusCode::OK);
    wait_for_reclamation(&node_b).await?;

    assert!(
        !doc_is_known(&node_b, &share_id).await?,
        "removal must drop the joined Space's document"
    );
    assert!(
        !blob_present(&node_b, hash).await?,
        "removal must reclaim the joiner's copy of the content"
    );
    assert!(
        root_b.path().join("shared.bin").exists(),
        "removal without purge must leave the materialized files in place"
    );
    assert!(!listed_ids(&node_b).await?.contains(&share_id));

    node_a.close().await;
    node_b.close().await;
    Ok(())
}

/// Spec: specs/space-identity.md § "Space Purge" [SPACE-009]
#[tokio::test(flavor = "multi_thread")]
async fn removal_keeps_a_blob_a_live_space_references() -> anyhow::Result<()> {
    let node = TestNode::start().await?;
    let kept_root = tempfile::tempdir()?;
    let doomed_root = tempfile::tempdir()?;
    let kept = create_share(&node, "kept", Some(kept_root.path().to_str().unwrap())).await?;
    let kept_id = kept["id"].as_str().unwrap().to_owned();
    let doomed = create_share(&node, "doomed", Some(doomed_root.path().to_str().unwrap())).await?;
    let doomed_id = doomed["id"].as_str().unwrap().to_owned();

    let shared = vec![0x21u8; 96 * 1024];
    let doomed_only = vec![0x42u8; 96 * 1024];
    tokio::fs::write(kept_root.path().join("shared.bin"), &shared).await?;
    tokio::fs::write(doomed_root.path().join("shared.bin"), &shared).await?;
    tokio::fs::write(doomed_root.path().join("doomed.bin"), &doomed_only).await?;
    wait_for_file_entry(&node, &kept_id, "shared.bin").await?;
    wait_for_file_entry(&node, &doomed_id, "shared.bin").await?;
    wait_for_file_entry(&node, &doomed_id, "doomed.bin").await?;

    let doomed_hashes = file_hashes(&node, &doomed_id).await?;
    assert_eq!(
        file_hashes(&node, &kept_id).await?["shared.bin"],
        doomed_hashes["shared.bin"],
        "identical content must share one blob hash"
    );

    assert_eq!(remove(&node, &doomed_id, false).await?, StatusCode::OK);
    wait_for_reclamation(&node).await?;

    assert!(
        !blob_present(&node, doomed_hashes["doomed.bin"]).await?,
        "the removed Space's exclusive content must be reclaimed"
    );
    assert!(
        blob_present(&node, doomed_hashes["shared.bin"]).await?,
        "a candidate a live Space still references must survive"
    );
    assert!(listed_ids(&node).await?.contains(&kept_id));

    node.close().await;
    Ok(())
}
