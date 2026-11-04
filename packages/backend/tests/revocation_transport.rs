//! Revocation versus the live transport.
//!
//! The default posture is Open mode, where revoking a peer removes its grants
//! and leaves its live connections up (AUTH-022). This scenario pins that
//! boundary on real endpoints: the revoked peer keeps its connection and the
//! content it already replicated, while a blob it never saw is refused on the
//! wire and never lands in its store.

mod common;

use std::time::Duration;

use common::peer_auth::cross_whitelist;
use common::share_ticket_flow::{create_share, join_share_raw};
use common::support::{TestNode, json_body, post_json};
use common::three_peer::{
    fetch_blob_from, file_hash, loopback_addr, wait_for_doc_entry, wait_for_file,
};
use common::ticket_string_helper::generate_ticket;
use http::StatusCode;
use tower::ServiceExt;

/// Spec: specs/authorization.md § "Periodic Authorization Enforcement" [AUTH-022]
///
/// A revoked peer keeps its connection — the transport is not the enforcement
/// boundary in Open mode — and every fetch it never held a grant for is
/// refused.
#[tokio::test(flavor = "multi_thread")]
async fn revoked_peer_in_open_mode_keeps_its_connection_and_new_fetch_is_denied()
-> anyhow::Result<()> {
    let node_a = TestNode::start().await?;
    let root_a = tempfile::tempdir()?;
    tokio::fs::write(root_a.path().join("before.bin"), b"content B already has").await?;
    let share = create_share(
        &node_a,
        "story-118-revoke-open",
        Some(root_a.path().to_str().expect("share root path")),
    )
    .await?;
    let share_id = share["id"].as_str().expect("share id").to_owned();
    wait_for_doc_entry(&node_a, &share_id, "before.bin").await?;

    let generated = generate_ticket(&node_a, &share_id, "Read").await?;
    let node_b = TestNode::start().await?;
    cross_whitelist(&node_a, &node_b);
    let root_b = tempfile::tempdir()?;
    let (status, joined_b) = join_share_raw(
        &node_b,
        &generated.ticket,
        &generated.entitlement_id,
        Some(root_b.path().to_str().expect("mirror root path")),
    )
    .await?;
    assert_eq!(status, StatusCode::OK, "B must join S: {joined_b}");
    wait_for_file(&root_b.path().join("before.bin"), b"content B already has").await?;

    // A transport connection from B that A tracks through its AuthHook.
    let conn = node_b
        .state
        .endpoint
        .connect(loopback_addr(&node_a), iroh_blobs::ALPN)
        .await?;
    let tracked = wait_for_tracked_connection(&node_a, &node_b, Duration::from_secs(30)).await?;

    // Revoke B through the endpoint an operator uses.
    let body = serde_json::json!({ "peerId": node_b.state.our_node_id }).to_string();
    let resp = node_a
        .app
        .clone()
        .oneshot(post_json("/api/peers/revoke", body)?)
        .await?;
    let status = resp.status();
    let revoked = json_body(resp).await?;
    assert_eq!(status, StatusCode::OK, "revoke must succeed: {revoked}");
    assert_eq!(revoked["revoked"], true, "B must be revoked: {revoked}");

    // The transport survives the revocation.
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert!(
        tracked.close_reason().is_none() && conn.close_reason().is_none(),
        "revoking a peer in open mode must not close its live connection"
    );
    assert!(
        !node_a
            .state
            .auth
            .live_connections(&node_b.state.endpoint.id())
            .is_empty(),
        "the revoked peer's live connection must stay tracked"
    );

    // Content published after the revocation is refused on the wire.
    tokio::fs::write(
        root_a.path().join("after.bin"),
        b"content only the owner has",
    )
    .await?;
    wait_for_doc_entry(&node_a, &share_id, "after.bin").await?;
    let new_hash = file_hash(&node_a, &share_id, "after.bin").await?;
    assert!(
        fetch_blob_from(&node_b, &node_a, new_hash).await.is_err(),
        "a revoked peer must be refused a blob it never fetched"
    );
    assert!(
        node_b.state.blobs.get_bytes(new_hash).await.is_err(),
        "the refused blob must not land in the revoked peer's store"
    );

    conn.close(iroh::endpoint::VarInt::from_u32(0), b"test done");
    node_a.close().await;
    node_b.close().await;
    Ok(())
}

/// Wait until `revoker` tracks a live connection to `peer`, returning one.
async fn wait_for_tracked_connection(
    revoker: &TestNode,
    peer: &TestNode,
    timeout: Duration,
) -> anyhow::Result<iroh::endpoint::Connection> {
    let deadline = tokio::time::Instant::now() + timeout;
    loop {
        if let Some(conn) = revoker
            .state
            .auth
            .live_connections(&peer.state.endpoint.id())
            .into_iter()
            .next()
        {
            return Ok(conn);
        }
        anyhow::ensure!(
            tokio::time::Instant::now() < deadline,
            "the revoker never tracked a connection to the peer"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}
