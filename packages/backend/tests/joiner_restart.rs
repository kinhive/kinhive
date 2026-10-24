//! Regression test: a joiner restart must re-establish live doc sync.
//!
//! `import_and_start_sync` starts live sync at redeem time only; without a
//! startup resume the local doc replica freezes after a restart and the
//! mirror loop keeps reading stale entries.

mod common;

use std::time::Duration;

use common::peer_auth::cross_whitelist;
use common::share_ticket_flow::{create_share, join_share_raw};
use common::support::{TestNode, wait_until};
use common::ticket_string_helper::{GeneratedTicket, generate_ticket};
use http::StatusCode;

#[tokio::test(flavor = "multi_thread")]
async fn joiner_restart_resumes_doc_sync() -> anyhow::Result<()> {
    let node_a = TestNode::start().await?;
    let root_a = tempfile::tempdir()?;
    let share = create_share(
        &node_a,
        "e2e-restart-resume",
        Some(root_a.path().to_str().unwrap()),
    )
    .await?;
    let share_id = share["id"].as_str().unwrap().to_owned();
    tokio::fs::write(root_a.path().join("before.txt"), b"before").await?;
    tokio::time::sleep(Duration::from_secs(3)).await;

    let GeneratedTicket {
        ticket,
        entitlement_id,
    } = generate_ticket(&node_a, &share_id, "Read").await?;
    let node_b = TestNode::start().await?;
    cross_whitelist(&node_a, &node_b);
    let root_b = tempfile::tempdir()?;
    let root_b_path = root_b.path().to_path_buf();
    let (status, body) = join_share_raw(
        &node_b,
        &ticket,
        &entitlement_id,
        Some(root_b.path().to_str().unwrap()),
    )
    .await?;
    assert_eq!(status, StatusCode::OK, "join must succeed: {body}");

    wait_until(Duration::from_secs(45), Duration::from_secs(1), || {
        let root_b_path = root_b_path.clone();
        async move { Ok(root_b_path.join("before.txt").exists()) }
    })
    .await
    .map_err(|_| anyhow::anyhow!("initial sync did not converge before restart"))?;

    // Restart the joiner on the same data dir.
    let dir = node_b.close_returning_dir().await;
    let node_b = TestNode::start_in(dir).await?;
    cross_whitelist(&node_a, &node_b);

    // A file added after the restart must reach the joiner: live doc sync is
    // resumed at startup.
    tokio::fs::write(root_a.path().join("after.txt"), b"after").await?;
    let synced = wait_until(Duration::from_secs(60), Duration::from_secs(2), || {
        let root_b_path = root_b_path.clone();
        async move { Ok(root_b_path.join("after.txt").exists()) }
    })
    .await;
    if synced.is_err() {
        use futures_util::StreamExt;
        use iroh_docs::store::Query;
        let doc_id = share_id.parse::<iroh_docs::NamespaceId>()?;
        let doc_a = node_a
            .state
            .docs
            .open(doc_id)
            .await?
            .ok_or_else(|| anyhow::anyhow!("owner doc not found"))?;
        let stream = doc_a
            .get_many(Query::single_latest_per_key().key_prefix("file:"))
            .await?;
        tokio::pin!(stream);
        let mut owner_entries = Vec::new();
        while let Some(entry) = stream.next().await {
            owner_entries.push(String::from_utf8_lossy(&entry?.key()[5..]).to_string());
        }
        return Err(anyhow::anyhow!(
            "doc sync did not resume after joiner restart; owner doc file entries: {owner_entries:?}"
        ));
    }
    Ok(())
}
