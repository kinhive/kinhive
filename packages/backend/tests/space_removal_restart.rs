//! Removal × restart contract: a removed Space stays removed across a backend
//! restart. The removal projection (the `sync:` event stream's `AllSyncStopped`
//! marker) is the source of truth; startup resume paths must skip removed
//! Spaces instead of re-registering them from `docs.list()`.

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

/// Spec: specs/space-identity.md § "Space Removal" [SPACE-004]
#[tokio::test(flavor = "multi_thread")]
async fn removed_space_does_not_resume_after_restart() -> anyhow::Result<()> {
    let node = TestNode::start().await?;
    let root = tempfile::tempdir()?;
    let share = create_share(
        &node,
        "removal-restart",
        Some(root.path().to_str().unwrap()),
    )
    .await?;
    let share_id = share["id"].as_str().unwrap().to_owned();
    let space_id = share_id.parse::<kinhive_backend::SpaceId>()?;
    let doc_id = share_id.parse::<iroh_docs::NamespaceId>()?;

    tokio::fs::write(root.path().join("probe.txt"), b"probe").await?;
    wait_until(Duration::from_secs(30), Duration::from_millis(500), || {
        let node = &node;
        let share_id = share_id.clone();
        async move { doc_has_file(node, &share_id, "probe.txt").await }
    })
    .await
    .map_err(|_| anyhow::anyhow!("watcher never published probe.txt before removal"))?;

    // Positive control: the live state the contract forbids after restart is
    // observable while the Space is alive.
    wait_until(Duration::from_secs(10), Duration::from_millis(500), || {
        let node = &node;
        async move {
            Ok(node.state.watchers.has_watcher(&space_id).await
                && node.state.read_sync.is_running(&space_id).await)
        }
    })
    .await
    .map_err(|_| anyhow::anyhow!("watcher/read-sync not observable while the Space is alive"))?;

    // Captured while the document still exists: after removal nothing can read
    // the entry back, and the index assertion below needs the hash.
    let probe_hash =
        {
            let doc =
                node.state.docs.open(doc_id).await?.ok_or_else(|| {
                    anyhow::anyhow!("the Space's document must exist before removal")
                })?;
            doc.get_one(Query::single_latest_per_key().key_exact("file:probe.txt"))
                .await?
                .ok_or_else(|| anyhow::anyhow!("probe.txt entry must exist before removal"))?
                .content_hash()
        };

    let remove_resp = node
        .app
        .clone()
        .oneshot(post_json(
            "/api/shareRemove",
            serde_json::json!({ "shareId": share_id }).to_string(),
        )?)
        .await?;
    assert_eq!(remove_resp.status(), StatusCode::OK);

    assert!(
        !matches!(node.state.docs.open(doc_id).await, Ok(Some(_))),
        "removal must drop the Space's document"
    );

    let dir = node.close_returning_dir().await;
    let node = TestNode::start_in(dir).await?;
    tokio::time::sleep(Duration::from_secs(2)).await;

    let listed = list_shares(&node).await?;
    let listed_ids: Vec<&str> = listed
        .as_array()
        .expect("sharesList must be an array")
        .iter()
        .filter_map(|share| share["id"].as_str())
        .collect();
    assert!(
        !listed_ids.contains(&share_id.as_str()),
        "a removed Space must stay absent from sharesList after a restart; listed: {listed_ids:?}"
    );

    assert!(
        !matches!(node.state.docs.open(doc_id).await, Ok(Some(_))),
        "a removed Space's document must not reappear after a restart"
    );
    assert!(
        !node.state.watchers.has_watcher(&space_id).await,
        "a removed Space must not restart its watcher after a restart"
    );
    assert!(
        !node.state.read_sync.is_running(&space_id).await,
        "a removed Space must not restart read-sync after a restart"
    );

    let share_key = kinhive_backend::blob_auth::ShareId::from_share_id(&share_id);
    assert!(
        !node
            .state
            .blob_share_index
            .shares_for_hash(&probe_hash)
            .await
            .contains(&share_key),
        "the blob-share index must not regain a removed Space's entries at startup"
    );

    node.close().await;
    Ok(())
}

/// Spec: specs/space-identity.md § "Space Removal" [SPACE-004]
#[tokio::test(flavor = "multi_thread")]
async fn removed_joined_space_does_not_resume_after_restart() -> anyhow::Result<()> {
    let node_a = TestNode::start().await?;
    let root_a = tempfile::tempdir()?;
    let node_b = TestNode::start().await?;
    cross_whitelist(&node_a, &node_b);
    let root_b = tempfile::tempdir()?;

    let share = create_share(
        &node_a,
        "removal-restart-joiner",
        Some(root_a.path().to_str().unwrap()),
    )
    .await?;
    let share_id = share["id"].as_str().unwrap().to_owned();
    tokio::fs::write(root_a.path().join("before.txt"), b"before").await?;
    tokio::time::sleep(Duration::from_secs(3)).await;

    let generated = generate_ticket(&node_a, &share_id, "Read").await?;
    let (status, body) = join_share_raw(
        &node_b,
        &generated.ticket,
        &generated.entitlement_id,
        Some(root_b.path().to_str().unwrap()),
    )
    .await?;
    assert_eq!(status, StatusCode::OK, "join must succeed: {body}");
    wait_until(Duration::from_secs(45), Duration::from_secs(1), || {
        let path = root_b.path().join("before.txt");
        async move { Ok(path.exists()) }
    })
    .await
    .map_err(|_| anyhow::anyhow!("initial sync did not converge before removal"))?;

    let remove_resp = node_b
        .app
        .clone()
        .oneshot(post_json(
            "/api/shareRemove",
            serde_json::json!({ "shareId": share_id }).to_string(),
        )?)
        .await?;
    assert_eq!(remove_resp.status(), StatusCode::OK);

    let dir_b = node_b.close_returning_dir().await;
    let node_b = TestNode::start_in(dir_b).await?;
    tokio::time::sleep(Duration::from_secs(2)).await;

    let space_id = share_id.parse::<kinhive_backend::SpaceId>()?;
    let doc_id = share_id.parse::<iroh_docs::NamespaceId>()?;
    let listed = list_shares(&node_b).await?;
    let listed_ids: Vec<&str> = listed
        .as_array()
        .expect("sharesList must be an array")
        .iter()
        .filter_map(|share| share["id"].as_str())
        .collect();
    assert!(
        !listed_ids.contains(&share_id.as_str()),
        "a removed joined Space must stay absent from sharesList after a restart; listed: {listed_ids:?}"
    );

    assert!(
        !matches!(node_b.state.docs.open(doc_id).await, Ok(Some(_))),
        "a removed joined Space's document must not reappear after a restart"
    );
    assert!(
        !node_b.state.watchers.has_watcher(&space_id).await,
        "a removed joined Space must not start a watcher after a restart"
    );
    assert!(
        !node_b.state.read_sync.is_running(&space_id).await,
        "a removed joined Space must not restart read-sync after a restart"
    );
    assert!(
        root_b.path().join("before.txt").exists(),
        "removal without purge must leave the joiner's materialized files in place"
    );

    node_a.close().await;
    node_b.close().await;
    Ok(())
}

/// Whether the share's doc replica holds a `file:` entry for `name`.
async fn doc_has_file(node: &TestNode, share_id: &str, name: &str) -> anyhow::Result<bool> {
    let doc_id = share_id.parse::<iroh_docs::NamespaceId>()?;
    let Some(doc) = node.state.docs.open(doc_id).await? else {
        return Ok(false);
    };
    let entry = doc
        .get_one(Query::single_latest_per_key().key_exact(format!("file:{name}")))
        .await?;
    Ok(entry.is_some())
}
