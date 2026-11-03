//! Churn and convergence across three peers.
//!
//! A owns share S; B and C join read-only and mirror it. C goes offline while
//! A edits, renames and deletes files, then restarts. All three peers must
//! converge to the same file tree and the same document entries.
//!
//! Concurrent conflicting writes are not covered: no second writer
//! exists. `/api/invites/create` always mints a Read ticket and the redeem
//! path builds a `Capability::Read` document ticket, so a peer other than the
//! namespace owner cannot write to the shared document.

mod common;

use std::collections::BTreeMap;

use common::issue_ticket_helper::issue_ticket_with_constraints;
use common::peer_auth::cross_whitelist;
use common::share_ticket_flow::{create_share, join_share_raw};
use common::support::TestNode;
use common::three_peer::{doc_file_hashes, mirror_tree, wait_for_doc_entry, wait_for_file};
use common::ticket_string_helper::generate_ticket;
use http::StatusCode;

/// Wait until `node`'s replica and mirror both match `expected`.
async fn wait_for_convergence(
    node_description: &str,
    node: &TestNode,
    share_id: &str,
    root: &std::path::Path,
    expected_tree: &BTreeMap<String, Vec<u8>>,
    expected_doc: &BTreeMap<String, String>,
) -> anyhow::Result<()> {
    common::support::wait_until(
        std::time::Duration::from_secs(90),
        std::time::Duration::from_millis(500),
        || {
            let expected_tree = expected_tree.clone();
            let expected_doc = expected_doc.clone();
            async move {
                let tree = mirror_tree(root)?;
                let doc = doc_file_hashes(node, share_id).await?;
                Ok(tree == expected_tree && doc == expected_doc)
            }
        },
    )
    .await
    .map_err(|_| {
        anyhow::anyhow!(
            "{node_description} did not converge; mirror {:?}",
            mirror_tree(root)
                .unwrap_or_default()
                .keys()
                .cloned()
                .collect::<Vec<_>>(),
        )
    })
}

/// Spec: specs/sync-reconciliation.md § "Read-Only Mirror Sync Lifecycle"
/// Spec: specs/sync-reconciliation.md § "Watcher Restoration on Startup" [SYNC-001]
///
/// Offline third peer. C is stopped while A adds, renames and deletes
/// files and B mirrors the result; after C restarts, all three peers converge
/// to an identical file tree and identical document entries.
#[tokio::test(flavor = "multi_thread")]
async fn offline_third_peer_converges_after_restart() -> anyhow::Result<()> {
    let node_a = TestNode::start().await?;
    let root_a = tempfile::tempdir()?;
    tokio::fs::write(root_a.path().join("alpha.txt"), b"alpha v1").await?;
    tokio::fs::write(root_a.path().join("beta.txt"), b"beta v1").await?;
    let share = create_share(
        &node_a,
        "three-peer-churn",
        Some(root_a.path().to_str().expect("utf-8 owner root")),
    )
    .await?;
    let share_id = share["id"].as_str().unwrap().to_owned();
    wait_for_doc_entry(&node_a, &share_id, "alpha.txt").await?;
    wait_for_doc_entry(&node_a, &share_id, "beta.txt").await?;

    let node_b = TestNode::start().await?;
    cross_whitelist(&node_a, &node_b);
    let root_b = tempfile::tempdir()?;
    let invite_b = generate_ticket(&node_a, &share_id, "Read").await?;
    let (status, joined_b) = join_share_raw(
        &node_b,
        &invite_b.ticket,
        &invite_b.entitlement_id,
        Some(root_b.path().to_str().expect("utf-8 mirror root")),
    )
    .await?;
    assert_eq!(status, StatusCode::OK, "B must join S: {joined_b}");
    wait_for_file(&root_b.path().join("alpha.txt"), b"alpha v1").await?;
    wait_for_file(&root_b.path().join("beta.txt"), b"beta v1").await?;

    let node_c = TestNode::start().await?;
    cross_whitelist(&node_a, &node_c);
    let root_c = tempfile::tempdir()?;
    // B's join consumed the single-use ticket, so the re-share that admits C
    // declares a consumer ceiling of two (AUTH-019).
    let invite_c =
        issue_ticket_with_constraints(&node_a, &share_id, r#"[{"type":"max_uses","max":2}]"#)
            .await?;
    let (status, joined_c) = join_share_raw(
        &node_c,
        invite_c["invite"].as_str().unwrap(),
        "",
        Some(root_c.path().to_str().expect("utf-8 mirror root")),
    )
    .await?;
    assert_eq!(status, StatusCode::OK, "C must join S: {joined_c}");
    wait_for_file(&root_c.path().join("alpha.txt"), b"alpha v1").await?;

    // Third peer goes offline; its data directory survives the restart.
    let dir_c = node_c.close_returning_dir().await;
    let root_c_path = root_c.path().to_path_buf();

    // A edits while C is offline: one add, one rename, one delete.
    tokio::fs::write(root_a.path().join("gamma.txt"), b"gamma v1").await?;
    tokio::fs::rename(
        root_a.path().join("alpha.txt"),
        root_a.path().join("alpha-renamed.txt"),
    )
    .await?;
    tokio::fs::remove_file(root_a.path().join("beta.txt")).await?;
    wait_for_doc_entry(&node_a, &share_id, "gamma.txt").await?;
    wait_for_doc_entry(&node_a, &share_id, "alpha-renamed.txt").await?;
    wait_for_file(&root_b.path().join("gamma.txt"), b"gamma v1").await?;
    wait_for_file(&root_b.path().join("alpha-renamed.txt"), b"alpha v1").await?;

    let expected_tree = mirror_tree(root_a.path())?;
    let expected_doc = doc_file_hashes(&node_a, &share_id).await?;
    assert_eq!(
        expected_tree.keys().cloned().collect::<Vec<_>>(),
        vec!["alpha-renamed.txt".to_string(), "gamma.txt".to_string()],
        "control: the owner published the post-churn tree"
    );
    assert_eq!(
        mirror_tree(root_b.path())?,
        expected_tree,
        "B must mirror the post-churn tree before the restart"
    );

    let node_c = TestNode::start_in(dir_c).await?;
    wait_for_convergence(
        "the restarted third peer",
        &node_c,
        &share_id,
        &root_c_path,
        &expected_tree,
        &expected_doc,
    )
    .await?;

    assert_eq!(
        doc_file_hashes(&node_b, &share_id).await?,
        expected_doc,
        "B and A must agree on the document entries"
    );
    assert_eq!(
        doc_file_hashes(&node_c, &share_id).await?,
        expected_doc,
        "C and A must agree on the document entries"
    );

    node_a.close().await;
    node_b.close().await;
    node_c.close().await;
    Ok(())
}
