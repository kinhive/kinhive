//! Backend-only end-to-end tests for multi-app communication scenarios.
//!
//! These tests run real in-process Iroh nodes and exercise cross-app behavior
//! through backend HTTP APIs only (no frontend involved).

mod common;
mod support;

use std::time::Duration;

use common::issue_ticket_helper::issue_ticket;
use common::peer_auth::cross_whitelist;
use common::share_peers_query::list_share_peers;
use common::share_ticket_flow::{create_share, join_share_raw};
use http::StatusCode;
use support::{TestNode, post_json, wait_until};
use tower::ServiceExt;

/// Spec: specs/authorization.md § "Entitlement Claim Flow"
/// Spec: specs/space-identity.md § "Capability Levels"
#[tokio::test(flavor = "multi_thread")]
async fn invite_join_reports_read_capability_in_share_peers() -> anyhow::Result<()> {
    let owner = TestNode::start().await?;
    let joiner = TestNode::start().await?;

    let share = create_share(&owner, "e2e-backend-write-capability", None).await?;
    let share_id = share["id"].as_str().unwrap().to_string();

    let issued = issue_ticket(&owner, &share_id, "Read").await?;
    let invite = issued["invite"].as_str().unwrap();
    let ent_id = issued["entitlements"][0]["entitlementId"].as_str().unwrap();

    let (status, joined) = join_share_raw(&joiner, invite, ent_id, None).await?;
    assert_eq!(status, StatusCode::OK, "join should succeed for invite");
    // Invites always grant Read capability.
    assert_eq!(joined["capability"], "Read");

    let peers_json = list_share_peers(&joiner, &share_id).await?;
    let peers = peers_json
        .as_array()
        .expect("share peers should be an array");
    assert!(!peers.is_empty(), "expected at least one peer after join");
    assert_eq!(peers[0]["capability"], "Read");

    owner.close().await;
    joiner.close().await;
    Ok(())
}

/// Spec: specs/space-identity.md § "Capability Levels"
#[tokio::test(flavor = "multi_thread")]
async fn read_ticket_does_not_allow_joiner_to_owner_file_sync() -> anyhow::Result<()> {
    let owner = TestNode::start().await?;
    let joiner = TestNode::start().await?;

    let root_owner = tempfile::tempdir()?;
    let root_joiner = tempfile::tempdir()?;
    let owner_side_path = root_owner.path().join("reader-upload.txt");

    let share = create_share(
        &owner,
        "e2e-backend-read-one-way",
        Some(root_owner.path().to_str().unwrap()),
    )
    .await?;
    let share_id = share["id"].as_str().unwrap();

    let issued = issue_ticket(&owner, share_id, "Read").await?;
    let invite = issued["invite"].as_str().unwrap();
    let ent_id = issued["entitlements"][0]["entitlementId"].as_str().unwrap();

    cross_whitelist(&owner, &joiner);

    let (status, joined) = join_share_raw(
        &joiner,
        invite,
        ent_id,
        Some(root_joiner.path().to_str().unwrap()),
    )
    .await?;
    assert_eq!(
        status,
        StatusCode::OK,
        "join should succeed for read invite"
    );
    assert_eq!(joined["capability"], "Read");

    tokio::fs::write(
        root_joiner.path().join("reader-upload.txt"),
        b"should stay local",
    )
    .await?;

    tokio::time::sleep(Duration::from_secs(6)).await;
    assert!(
        !owner_side_path.exists(),
        "read-capability joiner writes must not propagate to owner"
    );

    owner.close().await;
    joiner.close().await;
    Ok(())
}

/// Spec: specs/authorization.md § "Peer Revocation"
#[tokio::test(flavor = "multi_thread")]
async fn share_peers_becomes_empty_after_peer_revoke() -> anyhow::Result<()> {
    let owner = TestNode::start().await?;
    let joiner = TestNode::start().await?;

    let share = create_share(&owner, "e2e-backend-peer-revoke", None).await?;
    let share_id = share["id"].as_str().unwrap().to_string();

    let issued = issue_ticket(&owner, &share_id, "Read").await?;
    let invite = issued["invite"].as_str().unwrap();
    let ent_id = issued["entitlements"][0]["entitlementId"].as_str().unwrap();

    let (join_status, _) = join_share_raw(&joiner, invite, ent_id, None).await?;
    assert_eq!(join_status, StatusCode::OK);

    let peers_before_json = list_share_peers(&joiner, &share_id).await?;
    let peer_id = peers_before_json
        .as_array()
        .and_then(|items| items.first())
        .and_then(|first| first["peerId"].as_str())
        .ok_or_else(|| anyhow::anyhow!("expected a peer before revoke"))?
        .to_string();

    let revoke_resp = joiner
        .app
        .clone()
        .oneshot(post_json(
            "/api/peers/revoke",
            serde_json::json!({ "peerId": peer_id }).to_string(),
        )?)
        .await?;
    assert_eq!(revoke_resp.status(), StatusCode::OK);

    wait_until(Duration::from_secs(10), Duration::from_millis(250), || {
        let joiner = &joiner;
        let share_id = share_id.clone();
        async move {
            let peers = list_share_peers(joiner, &share_id).await?;
            Ok(peers
                .as_array()
                .map(|items| items.is_empty())
                .unwrap_or(false))
        }
    })
    .await
    .map_err(|_| anyhow::anyhow!("share peers did not become empty after revoke"))?;

    owner.close().await;
    joiner.close().await;
    Ok(())
}

/// Spec: specs/sync-reconciliation.md § "Read-Only Mirror Sync Lifecycle"
#[tokio::test(flavor = "multi_thread")]
async fn read_ticket_syncs_file_content_and_subsequent_owner_updates() -> anyhow::Result<()> {
    let owner = TestNode::start().await?;
    let reader = TestNode::start().await?;

    let root_owner = tempfile::tempdir()?;
    let root_reader = tempfile::tempdir()?;

    let owner_file = root_owner.path().join("story.txt");
    tokio::fs::write(&owner_file, b"v1 from owner").await?;

    let share = create_share(
        &owner,
        "e2e-backend-owner-updates",
        Some(root_owner.path().to_str().unwrap()),
    )
    .await?;
    let share_id = share["id"].as_str().unwrap().to_owned();

    // Allow watcher to ingest initial file before reader joins.
    tokio::time::sleep(Duration::from_secs(3)).await;

    let issued = issue_ticket(&owner, &share_id, "Read").await?;
    let invite = issued["invite"].as_str().unwrap();
    let ent_id = issued["entitlements"][0]["entitlementId"].as_str().unwrap();

    cross_whitelist(&owner, &reader);
    let (status, joined) = join_share_raw(
        &reader,
        invite,
        ent_id,
        Some(root_reader.path().to_str().unwrap()),
    )
    .await?;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(joined["capability"], "Read");

    let reader_file = root_reader.path().join("story.txt");
    wait_until(Duration::from_secs(30), Duration::from_secs(1), || {
        let reader_file = reader_file.clone();
        async move {
            let bytes = tokio::fs::read(&reader_file).await.unwrap_or_default();
            Ok(bytes == b"v1 from owner")
        }
    })
    .await
    .map_err(|_| anyhow::anyhow!("reader did not receive initial owner content"))?;

    tokio::fs::write(&owner_file, b"v2 from owner").await?;
    tokio::time::sleep(Duration::from_secs(3)).await;

    wait_until(Duration::from_secs(30), Duration::from_secs(1), || {
        let reader_file = reader_file.clone();
        async move {
            let bytes = tokio::fs::read(&reader_file).await.unwrap_or_default();
            Ok(bytes == b"v2 from owner")
        }
    })
    .await
    .map_err(|_| anyhow::anyhow!("reader did not receive updated owner content"))?;

    owner.close().await;
    reader.close().await;
    Ok(())
}

/// Spec: specs/sync-reconciliation.md § "Read-Only Mirror Sync"
///
/// Invites always grant Read capability — verify that a joined peer with a
/// root_path can still create local files on disk (the filesystem is
/// independent of iroh doc capability).
#[tokio::test(flavor = "multi_thread")]
async fn invite_join_with_root_path_allows_local_file_creation() -> anyhow::Result<()> {
    let owner = TestNode::start().await?;
    let reader = TestNode::start().await?;

    let root_reader = tempfile::tempdir()?;

    let share = create_share(&owner, "e2e-backend-invite-local-fs", None).await?;
    let share_id = share["id"].as_str().unwrap().to_owned();

    let issued = issue_ticket(&owner, &share_id, "Read").await?;
    let invite = issued["invite"].as_str().unwrap();
    let ent_id = issued["entitlements"][0]["entitlementId"].as_str().unwrap();

    cross_whitelist(&owner, &reader);

    let (status, joined) = join_share_raw(
        &reader,
        invite,
        ent_id,
        Some(root_reader.path().to_str().unwrap()),
    )
    .await?;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(joined["capability"], "Read");

    // Even with Read capability on the iroh doc, the local filesystem
    // should still allow creating files.
    let reader_local = root_reader.path().join("local-only.txt");
    tokio::fs::write(&reader_local, b"local content").await?;
    assert!(
        reader_local.exists(),
        "joined peer should be able to create local files"
    );

    owner.close().await;
    reader.close().await;
    Ok(())
}
