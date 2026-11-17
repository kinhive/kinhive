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
use common::support::{TestNode, get_request, json_body, post_json, wait_until};
use common::three_peer::{
    fetch_blob_from, file_hash, loopback_addr, wait_for_doc_entry, wait_for_file,
};
use common::ticket_string_helper::generate_ticket;
use http::StatusCode;
use kinhive_backend::sync::content_discovery::RegistryDiscovery;
use std::str::FromStr;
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

/// Spec: specs/authorization.md § "Revocation Boundary" [AUTH-042]
///
/// Revocation is decided on the revoker and never announced: the revoked peer
/// keeps its own trust row toward the owner, so it goes on offering the owner
/// as a provider, and the only signal it gets is the fetch that fails.
#[tokio::test(flavor = "multi_thread")]
async fn revoked_peer_sees_the_fetch_failure_and_keeps_trusting_the_owner() -> anyhow::Result<()> {
    let node_a = TestNode::start().await?;
    let root_a = tempfile::tempdir()?;
    tokio::fs::write(root_a.path().join("before.bin"), b"content B already has").await?;
    let share = create_share(
        &node_a,
        "story-503-revocation-boundary",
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

    // The joiner's own trust row toward the owner. This is the control the
    // assertion after the revocation re-reads.
    let provider = iroh::EndpointId::from_str(&node_a.state.our_node_id)?;
    let discovery_b = RegistryDiscovery::new(&node_b.state, &share_id);
    wait_until(Duration::from_secs(30), Duration::from_millis(200), || {
        let discovery_b = discovery_b.clone();
        async move {
            Ok(discovery_b
                .trusted_providers_for_space()
                .await
                .contains(&provider))
        }
    })
    .await?;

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

    // A publishes after the revocation. The entry still reaches B's replica —
    // docs sync has no per-Space admission gate — so B asks for bytes it will
    // never be served (AUTH-031).
    tokio::fs::write(
        root_a.path().join("after.bin"),
        b"content only the owner has",
    )
    .await?;
    wait_for_doc_entry(&node_a, &share_id, "after.bin").await?;
    wait_for_doc_entry(&node_b, &share_id, "after.bin").await?;

    // The only signal the revoked peer gets: one content-fetch failure against
    // the path, surfaced as a sync error rather than a revocation notice.
    let failure = wait_for_content_fetch_failure(&node_b, &share_id, "after.bin").await?;
    let cause = failure["details"].as_str().unwrap_or_default();
    assert!(
        cause.contains("denied"),
        "the recorded cause must name a refusal, not a transport failure: {failure}"
    );
    wait_for_sync_error(&node_b, &share_id).await?;
    assert!(
        !root_b.path().join("after.bin").exists(),
        "the refused blob must never materialize in the revoked peer's mirror"
    );

    // The one-sidedness itself: B never revoked A, so its own trust row
    // survives and it keeps offering A as a provider.
    let trusted = discovery_b.trusted_providers_for_space().await;
    assert!(
        trusted.contains(&provider),
        "the revoked peer must keep its own trust row toward the owner {provider}: {trusted:?}"
    );

    node_a.close().await;
    node_b.close().await;
    Ok(())
}

/// Wait until the share reports a sync error, returning its progress payload.
async fn wait_for_sync_error(node: &TestNode, share_id: &str) -> anyhow::Result<serde_json::Value> {
    let uri = format!("/api/shareSyncProgress?shareId={share_id}");
    let deadline = tokio::time::Instant::now() + Duration::from_secs(90);
    loop {
        let resp = node.app.clone().oneshot(get_request(&uri)?).await?;
        let body = json_body(resp).await?;
        if body["isError"].as_bool() == Some(true) {
            return Ok(body);
        }
        anyhow::ensure!(
            tokio::time::Instant::now() < deadline,
            "share {share_id} never reported a sync error: {body}"
        );
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

/// Wait until `path` has a `content_fetch_failed` conflict on `node`.
async fn wait_for_content_fetch_failure(
    node: &TestNode,
    share_id: &str,
    path: &str,
) -> anyhow::Result<serde_json::Value> {
    let uri = format!("/api/shareConflicts?shareId={share_id}");
    let deadline = tokio::time::Instant::now() + Duration::from_secs(90);
    loop {
        let resp = node.app.clone().oneshot(get_request(&uri)?).await?;
        let body = json_body(resp).await?;
        let found = body.as_array().and_then(|rows| {
            rows.iter()
                .find(|row| row["relativePath"] == path && row["kind"] == "content_fetch_failed")
                .cloned()
        });
        if let Some(row) = found {
            return Ok(row);
        }
        anyhow::ensure!(
            tokio::time::Instant::now() < deadline,
            "{path} never recorded a content-fetch failure: {body}"
        );
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}
