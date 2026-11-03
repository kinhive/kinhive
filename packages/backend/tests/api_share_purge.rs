//! Share purge contract: `POST /api/shareRemove` with `purge: true` drops the
//! share's document, local state and (joiner side) materialized files, and the
//! share stays gone across a backend restart.

mod common;

use std::time::Duration;

use common::peer_auth::cross_whitelist;
use common::share_list_query::list_shares;
use common::share_ticket_flow::{create_share, join_share_raw};
use common::support::{TestNode, json_body, post_json, wait_until};
use common::ticket_string_helper::generate_ticket;
use http::StatusCode;
use tower::ServiceExt;

async fn purge(node: &TestNode, share_id: &str) -> anyhow::Result<StatusCode> {
    let resp = node
        .app
        .clone()
        .oneshot(post_json(
            "/api/shareRemove",
            serde_json::json!({ "shareId": share_id, "purge": true }).to_string(),
        )?)
        .await?;
    let status = resp.status();
    if status != StatusCode::OK {
        eprintln!("purge response: {}", json_body(resp).await?);
    }
    Ok(status)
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

/// Spec: specs/space-identity.md § "Space Purge" [SPACE-005]
/// Spec: specs/space-identity.md § "Space Purge" [SPACE-007]
/// Spec: specs/space-identity.md § "Space Purge" [SPACE-008]
#[tokio::test(flavor = "multi_thread")]
async fn purged_joined_share_is_gone_and_stays_gone_after_restart() -> anyhow::Result<()> {
    let node_a = TestNode::start().await?;
    let root_a = tempfile::tempdir()?;
    let node_b = TestNode::start().await?;
    cross_whitelist(&node_a, &node_b);
    let parent_b = tempfile::tempdir()?;
    let root_b = parent_b.path().join("joined-target");
    std::fs::create_dir(&root_b)?;

    let kept = create_share(&node_a, "kept", Some(root_a.path().to_str().unwrap())).await?;
    let kept_id = kept["id"].as_str().unwrap().to_owned();
    let doomed_root = tempfile::tempdir()?;
    tokio::fs::create_dir(doomed_root.path().join("sub")).await?;
    tokio::fs::write(doomed_root.path().join("sub/file.txt"), b"payload").await?;
    let doomed = create_share(
        &node_a,
        "doomed",
        Some(doomed_root.path().to_str().unwrap()),
    )
    .await?;
    let doomed_id = doomed["id"].as_str().unwrap().to_owned();
    tokio::fs::write(root_a.path().join("keep.txt"), b"keep").await?;
    tokio::time::sleep(Duration::from_secs(3)).await;

    let ticket = generate_ticket(&node_a, &doomed_id, "Read").await?;
    let (status, body) = join_share_raw(
        &node_b,
        &ticket.ticket,
        &ticket.entitlement_id,
        Some(root_b.to_str().unwrap()),
    )
    .await?;
    assert_eq!(status, StatusCode::OK, "join must succeed: {body}");

    let kept_ticket = generate_ticket(&node_a, &kept_id, "Read").await?;
    let root_b_kept = tempfile::tempdir()?;
    let (status, body) = join_share_raw(
        &node_b,
        &kept_ticket.ticket,
        &kept_ticket.entitlement_id,
        Some(root_b_kept.path().to_str().unwrap()),
    )
    .await?;
    assert_eq!(status, StatusCode::OK, "second join must succeed: {body}");

    wait_until(Duration::from_secs(45), Duration::from_secs(1), || {
        let path = root_b.join("sub/file.txt");
        let kept_path = root_b_kept.path().join("keep.txt");
        async move { Ok(path.exists() && kept_path.exists()) }
    })
    .await
    .map_err(|_| {
        anyhow::anyhow!(
            "initial sync did not converge before purge: nested={} kept={}",
            root_b.join("sub/file.txt").exists(),
            root_b_kept.path().join("keep.txt").exists()
        )
    })?;

    assert_eq!(purge(&node_b, &doomed_id).await?, StatusCode::OK);

    assert!(!listed_ids(&node_b).await?.contains(&doomed_id));
    assert!(
        !doc_is_known(&node_b, &doomed_id).await?,
        "the purged document must be dropped from docs.list()"
    );
    assert!(
        !root_b.exists(),
        "the materialized directory must be removed"
    );
    assert!(
        node_b
            .state
            .ticket_store
            .list_joined()
            .await?
            .iter()
            .all(|row| row.share_id != doomed_id),
        "the joined ticket must be deleted"
    );
    assert!(
        node_b
            .state
            .mirror_state
            .get_read_mirror_root(&doomed_id)
            .await?
            .is_none()
    );

    assert!(
        listed_ids(&node_b).await?.contains(&kept_id),
        "purge must leave other shares intact"
    );
    assert!(root_b_kept.path().join("keep.txt").exists());

    let (status, body) = join_share_raw(
        &node_b,
        &generate_ticket(&node_a, &doomed_id, "Read").await?.ticket,
        "",
        Some(root_b.to_str().unwrap()),
    )
    .await?;
    assert_eq!(
        status,
        StatusCode::CONFLICT,
        "re-joining a purged share must be refused: {body}"
    );
    assert!(!root_b.exists());

    let dir_b = node_b.close_returning_dir().await;
    let node_b = TestNode::start_in(dir_b).await?;
    tokio::time::sleep(Duration::from_secs(2)).await;

    assert!(!listed_ids(&node_b).await?.contains(&doomed_id));
    assert!(!doc_is_known(&node_b, &doomed_id).await?);
    assert!(
        !root_b.exists(),
        "the target directory must not be recreated at startup"
    );
    let doomed_doc_id = doomed_id.parse::<iroh_docs::NamespaceId>()?;
    assert!(!node_b.state.watchers.has_watcher(&doomed_doc_id).await);
    assert!(!node_b.state.read_sync.is_running(&doomed_doc_id).await);
    assert!(listed_ids(&node_b).await?.contains(&kept_id));
    assert!(
        listed_ids(&node_a).await?.contains(&doomed_id),
        "a joiner purge must not remove the share on the owner"
    );

    node_a.close().await;
    node_b.close().await;
    Ok(())
}

/// Spec: specs/space-identity.md § "Space Purge" [SPACE-005]
#[tokio::test(flavor = "multi_thread")]
async fn purged_joined_share_keeps_local_only_files() -> anyhow::Result<()> {
    let node_a = TestNode::start().await?;
    let root_a = tempfile::tempdir()?;
    let node_b = TestNode::start().await?;
    cross_whitelist(&node_a, &node_b);
    let root_b = tempfile::tempdir()?;

    let share = create_share(&node_a, "mixed", Some(root_a.path().to_str().unwrap())).await?;
    let share_id = share["id"].as_str().unwrap().to_owned();
    tokio::fs::write(root_a.path().join("shared.txt"), b"shared").await?;
    tokio::fs::write(root_b.path().join("mine.txt"), b"mine").await?;
    tokio::time::sleep(Duration::from_secs(3)).await;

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
        let path = root_b.path().join("shared.txt");
        async move { Ok(path.exists()) }
    })
    .await
    .map_err(|_| anyhow::anyhow!("initial sync did not converge before purge"))?;

    assert_eq!(purge(&node_b, &share_id).await?, StatusCode::OK);

    assert!(!root_b.path().join("shared.txt").exists());
    assert_eq!(std::fs::read(root_b.path().join("mine.txt"))?, b"mine");

    node_a.close().await;
    node_b.close().await;
    Ok(())
}

/// Spec: specs/space-identity.md § "Space Purge" [SPACE-006]
#[tokio::test(flavor = "multi_thread")]
async fn purged_owned_share_is_dropped_but_source_files_survive() -> anyhow::Result<()> {
    let node = TestNode::start().await?;
    let root = tempfile::tempdir()?;
    let other_root = tempfile::tempdir()?;

    let share = create_share(&node, "owned", Some(root.path().to_str().unwrap())).await?;
    let share_id = share["id"].as_str().unwrap().to_owned();
    let other = create_share(&node, "other", Some(other_root.path().to_str().unwrap())).await?;
    let other_id = other["id"].as_str().unwrap().to_owned();
    tokio::fs::write(root.path().join("mine.txt"), b"mine").await?;
    generate_ticket(&node, &share_id, "Read").await?;

    assert_eq!(purge(&node, &share_id).await?, StatusCode::OK);

    assert!(!listed_ids(&node).await?.contains(&share_id));
    assert!(!doc_is_known(&node, &share_id).await?);
    assert!(
        node.state
            .ticket_store
            .list_projected_issued_tickets()
            .await?
            .iter()
            .filter(|t| t.share_id == share_id)
            .all(|t| matches!(
                t.status,
                kinhive_backend::ticket_policy::TicketStatus::Revoked
            )),
        "no ticket may stay active for a purged share"
    );
    assert_eq!(
        std::fs::read(root.path().join("mine.txt"))?,
        b"mine",
        "an owner purge must never touch the source directory"
    );
    assert!(listed_ids(&node).await?.contains(&other_id));

    let dir = node.close_returning_dir().await;
    let node = TestNode::start_in(dir).await?;
    assert!(!listed_ids(&node).await?.contains(&share_id));
    assert!(!doc_is_known(&node, &share_id).await?);
    let doc_id = share_id.parse::<iroh_docs::NamespaceId>()?;
    assert!(!node.state.watchers.has_watcher(&doc_id).await);
    assert!(!node.state.read_sync.is_running(&doc_id).await);

    node.close().await;
    Ok(())
}

/// Spec: specs/space-identity.md § "Space Purge" [SPACE-005]
#[tokio::test(flavor = "multi_thread")]
async fn purge_unknown_share_is_not_found() -> anyhow::Result<()> {
    let node = TestNode::start().await?;
    let share = create_share(&node, "x", None).await?;
    let share_id = share["id"].as_str().unwrap().to_owned();
    assert_eq!(purge(&node, &share_id).await?, StatusCode::OK);
    assert_eq!(purge(&node, &share_id).await?, StatusCode::NOT_FOUND);
    node.close().await;
    Ok(())
}
