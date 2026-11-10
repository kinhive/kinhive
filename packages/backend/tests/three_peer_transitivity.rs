//! Transitivity of permissions across three peers.
//!
//! A owns share S; B joins S through a Read invite. These scenarios pin the
//! CURRENT semantics of passing access on to a third peer C:
//! - AUTH-015 — re-share by a joiner and the capability ceiling: what happens
//!   when B issues an invite for S, and that access obtained through B never
//!   exceeds Read;
//! - AUTH-016 — revocation cascade: what A revoking B does to C's access state;
//! - AUTH-017/AUTH-018 — B as a content provider: whether a read-only joiner
//!   serves a blob it holds, and whether an ungranted peer is refused by every
//!   provider.
//!
//! AUTH-015, AUTH-017 and AUTH-018 state the contract; AUTH-016 records the
//! current, non-transitive revocation behaviour.

mod common;

use std::time::Duration;

use common::peer_auth::cross_whitelist;
use common::share_list_query::list_shares;
use common::share_peers_query::list_share_peers;
use common::share_ticket_flow::{create_share, join_share_raw};
use common::support::{TestNode, get_request, json_body, post_json, wait_until};
use common::three_peer::{fetch_blob_from, file_hash, wait_for_doc_entry, wait_for_file};
use common::ticket_string_helper::generate_ticket;
use http::StatusCode;
use kinhive_backend::blob_auth::{
    BlobAccessDecision, InternalBlobAllowList, authorize_blob_access,
};
use tower::ServiceExt;

/// POST /api/invites/create on `node`, returning status + body so a refusal
/// stays observable instead of panicking inside a helper.
async fn issue_invite(
    node: &TestNode,
    space_id: &str,
) -> anyhow::Result<(StatusCode, serde_json::Value)> {
    let body = serde_json::json!({ "spaceId": space_id, "linkTtlSecs": 3600 }).to_string();
    let resp = node
        .app
        .clone()
        .oneshot(post_json("/api/invites/create", body)?)
        .await?;
    let status = resp.status();
    Ok((status, json_body(resp).await?))
}

/// The `mode` of the node's issued ticket for `share_id`, if one exists.
async fn issued_mode(node: &TestNode, share_id: &str) -> anyhow::Result<Option<String>> {
    let resp = node
        .app
        .clone()
        .oneshot(get_request("/api/tickets/issued")?)
        .await?;
    let body = json_body(resp).await?;
    Ok(body
        .as_array()
        .and_then(|items| items.iter().find(|item| item["shareId"] == share_id))
        .and_then(|item| item["mode"].as_str())
        .map(str::to_owned))
}

/// The `capability` the node recorded for `share_id` in its share list.
async fn listed_capability(node: &TestNode, share_id: &str) -> anyhow::Result<Option<String>> {
    let shares = list_shares(node).await?;
    Ok(shares
        .as_array()
        .and_then(|items| items.iter().find(|item| item["id"] == share_id))
        .and_then(|item| item["capability"].as_str())
        .map(str::to_owned))
}

/// Spec: specs/authorization.md § "Re-Share Transitivity" [AUTH-015]
/// Spec: specs/authorization.md § "Ticket-Based Access"
///
/// Re-share by a joiner. B holds Read on S and tries to issue an
/// invite for S to C. Current behavior: invite issuance is not owner-gated —
/// a Read joiner CAN re-share S, but the minted ticket is always Read-mode,
/// so the re-share never exceeds B's own capability.
#[tokio::test(flavor = "multi_thread")]
async fn read_joiner_re_share_outcome_is_pinned() -> anyhow::Result<()> {
    let node_a = TestNode::start().await?;
    let root_a = tempfile::tempdir()?;
    let share = create_share(
        &node_a,
        "three-peer-reshare",
        Some(root_a.path().to_str().unwrap()),
    )
    .await?;
    let share_id = share["id"].as_str().unwrap().to_owned();
    assert_eq!(
        listed_capability(&node_a, &share_id).await?.as_deref(),
        Some("Write"),
        "control: the share creator holds Write on S"
    );

    let generated = generate_ticket(&node_a, &share_id, "Read").await?;
    let node_b = TestNode::start().await?;
    cross_whitelist(&node_a, &node_b);
    let root_b = tempfile::tempdir()?;
    let (status, joined) = join_share_raw(
        &node_b,
        &generated.ticket,
        &generated.entitlement_id,
        Some(root_b.path().to_str().unwrap()),
    )
    .await?;
    assert_eq!(
        status,
        StatusCode::OK,
        "B must join S via A's Read invite: {joined}"
    );
    assert_eq!(
        joined["capability"], "Read",
        "control: B joined read-only: {joined}"
    );

    // B (Read joiner) tries to issue an invite for S to C.
    let (status, body) = issue_invite(&node_b, &share_id).await?;
    assert_eq!(
        status,
        StatusCode::OK,
        "current behavior: invite issuance is not owner-gated, so a Read joiner may re-share S: {body}"
    );
    assert!(
        body["invite"]
            .as_str()
            .is_some_and(|invite| !invite.is_empty()),
        "the re-share must carry an invite string: {body}"
    );

    // The re-share can never exceed B's own Read capability.
    assert_eq!(
        issued_mode(&node_b, &share_id).await?.as_deref(),
        Some("Read"),
        "the joiner-minted ticket must stay within B's Read capability"
    );

    node_a.close().await;
    node_b.close().await;
    Ok(())
}

/// Spec: specs/authorization.md § "Re-Share Transitivity" [AUTH-015]
/// Spec: specs/authorization.md § "Entitlement Claim Flow"
///
/// Capability ceiling. C obtains access to S through B (a Read
/// joiner) via B's re-share invite. C's capability must be exactly Read on
/// every observable surface, and no path through B may mint Write.
#[tokio::test(flavor = "multi_thread")]
async fn access_through_read_joiner_never_exceeds_read() -> anyhow::Result<()> {
    let node_a = TestNode::start().await?;
    let root_a = tempfile::tempdir()?;
    let share = create_share(
        &node_a,
        "three-peer-ceiling",
        Some(root_a.path().to_str().unwrap()),
    )
    .await?;
    let share_id = share["id"].as_str().unwrap().to_owned();

    let generated = generate_ticket(&node_a, &share_id, "Read").await?;
    let node_b = TestNode::start().await?;
    cross_whitelist(&node_a, &node_b);
    let root_b = tempfile::tempdir()?;
    let (status, joined_b) = join_share_raw(
        &node_b,
        &generated.ticket,
        &generated.entitlement_id,
        Some(root_b.path().to_str().unwrap()),
    )
    .await?;
    assert_eq!(status, StatusCode::OK, "B must join S: {joined_b}");
    assert_eq!(joined_b["capability"], "Read");

    // C obtains access through B's re-share.
    let (status, reshare) = issue_invite(&node_b, &share_id).await?;
    assert_eq!(
        status,
        StatusCode::OK,
        "current behavior: a Read joiner may re-share S: {reshare}"
    );
    let invite_c = reshare["invite"].as_str().unwrap_or_default();
    let entitlement_c = reshare["entitlementId"].as_str().unwrap_or_default();

    let node_c = TestNode::start().await?;
    cross_whitelist(&node_b, &node_c);
    let root_c = tempfile::tempdir()?;
    let (status, joined_c) = join_share_raw(
        &node_c,
        invite_c,
        entitlement_c,
        Some(root_c.path().to_str().unwrap()),
    )
    .await?;
    assert_eq!(
        status,
        StatusCode::OK,
        "C must join S via B's re-share: {joined_c}"
    );

    // Ceiling: second-generation access is exactly Read on every surface.
    assert_eq!(
        joined_c["capability"], "Read",
        "C must never gain more than B's own capability: {joined_c}"
    );
    assert_eq!(
        listed_capability(&node_c, &share_id).await?.as_deref(),
        Some("Read"),
        "C's recorded capability on S must stay Read"
    );
    let (status, onward) = issue_invite(&node_c, &share_id).await?;
    assert_eq!(
        status,
        StatusCode::OK,
        "current behavior: C can pass access onward, but capped: {onward}"
    );
    assert_eq!(
        issued_mode(&node_c, &share_id).await?.as_deref(),
        Some("Read"),
        "tickets minted further down the chain must stay Read-mode"
    );

    // No path through a non-owner mints Write: Write tickets need the
    // namespace secret that only the creator holds.
    assert!(
        kinhive_backend::services::share_service::issue_ticket(
            &node_b.state,
            &share_id,
            "Write",
            None,
            None,
            1,
            Some(3600)
        )
        .await
        .is_err(),
        "a Read joiner must not be able to mint a Write ticket for S"
    );
    assert!(
        kinhive_backend::services::share_service::issue_ticket(
            &node_c.state,
            &share_id,
            "Write",
            None,
            None,
            1,
            Some(3600)
        )
        .await
        .is_err(),
        "a peer holding access through a joiner must not be able to mint a Write ticket for S"
    );
    // Control: the same call on the owner succeeds, so the two denials above
    // prove a capability ceiling rather than a broken mint path.
    assert!(
        kinhive_backend::services::share_service::issue_ticket(
            &node_a.state,
            &share_id,
            "Write",
            None,
            None,
            1,
            Some(3600)
        )
        .await
        .is_ok(),
        "control: the owner holds the namespace secret and must be able to mint a Write ticket"
    );

    node_a.close().await;
    node_b.close().await;
    node_c.close().await;
    Ok(())
}

/// Whether `peers` (an `/api/sharePeers` payload) contains `peer_id`.
fn contains_peer(peers: &serde_json::Value, peer_id: &str) -> bool {
    peers
        .as_array()
        .is_some_and(|items| items.iter().any(|item| item["peerId"] == peer_id))
}

/// C's observable access state: S still listed as Read and B still recorded
/// as the peer that granted access.
async fn assert_c_access(
    node_c: &TestNode,
    share_id: &str,
    node_b_id: &str,
    when: &str,
) -> anyhow::Result<()> {
    assert_eq!(
        listed_capability(node_c, share_id).await?.as_deref(),
        Some("Read"),
        "C must still hold Read on S {when}"
    );
    let peers = list_share_peers(node_c, share_id).await?;
    assert!(
        contains_peer(&peers, node_b_id),
        "C's grant from B must survive {when}: {peers}"
    );
    Ok(())
}

/// Spec: specs/authorization.md § "Re-Share Transitivity" [AUTH-016]
/// Spec: specs/authorization.md § "Peer Revocation"
///
/// Revocation cascade. C obtained access through B; A then revokes B
/// outright. Current behavior: revocation is local to the revoking node — it
/// removes B's grants and whitelist entry on A, but C's second-generation
/// access is independent and survives the next authorization sweep and
/// restarts of A, B and C.
#[tokio::test(flavor = "multi_thread")]
async fn revoking_the_middle_peer_does_not_cascade_to_third_peer() -> anyhow::Result<()> {
    let node_a = TestNode::start().await?;
    let root_a = tempfile::tempdir()?;
    let share = create_share(
        &node_a,
        "three-peer-cascade",
        Some(root_a.path().to_str().unwrap()),
    )
    .await?;
    let share_id = share["id"].as_str().unwrap().to_owned();

    let generated = generate_ticket(&node_a, &share_id, "Read").await?;
    let node_b = TestNode::start().await?;
    cross_whitelist(&node_a, &node_b);
    let root_b = tempfile::tempdir()?;
    let (status, joined_b) = join_share_raw(
        &node_b,
        &generated.ticket,
        &generated.entitlement_id,
        Some(root_b.path().to_str().unwrap()),
    )
    .await?;
    assert_eq!(status, StatusCode::OK, "B must join S: {joined_b}");

    let (status, reshare) = issue_invite(&node_b, &share_id).await?;
    assert_eq!(
        status,
        StatusCode::OK,
        "current behavior: B may re-share S: {reshare}"
    );
    let node_c = TestNode::start().await?;
    cross_whitelist(&node_b, &node_c);
    let root_c = tempfile::tempdir()?;
    let (status, joined_c) = join_share_raw(
        &node_c,
        reshare["invite"].as_str().unwrap_or_default(),
        reshare["entitlementId"].as_str().unwrap_or_default(),
        Some(root_c.path().to_str().unwrap()),
    )
    .await?;
    assert_eq!(status, StatusCode::OK, "C must join S via B: {joined_c}");

    let node_b_id = node_b.state.endpoint.id().to_string();
    let node_c_id = node_c.state.endpoint.id().to_string();

    // A revokes B outright.
    let resp = node_a
        .app
        .clone()
        .oneshot(post_json(
            "/api/peers/revoke",
            serde_json::json!({ "peerId": node_b_id }).to_string(),
        )?)
        .await?;
    assert_eq!(resp.status(), StatusCode::OK, "A must be able to revoke B");

    // The revocation lands on A's own projection ...
    wait_until(Duration::from_secs(10), Duration::from_millis(250), || {
        let node_a = &node_a;
        let share_id = share_id.clone();
        async move {
            let peers = list_share_peers(node_a, &share_id).await?;
            Ok(peers.as_array().is_some_and(|items| items.is_empty()))
        }
    })
    .await
    .map_err(|_| anyhow::anyhow!("A must drop its grant for B after the revoke"))?;

    // ... and a full authorization sweep interval later nothing has cascaded
    // to the second-generation grant.
    tokio::time::sleep(Duration::from_secs(12)).await;
    assert_c_access(
        &node_c,
        &share_id,
        &node_b_id,
        "after A revoked B and the next sweep ran",
    )
    .await?;
    let peers_b = list_share_peers(&node_b, &share_id).await?;
    assert!(
        contains_peer(&peers_b, &node_c_id),
        "B's grant for C must survive A's revocation of B: {peers_b}"
    );

    // C's access state also survives a restart of each peer.
    let dir_a = node_a.close_returning_dir().await;
    let node_a = TestNode::start_in(dir_a).await?;
    assert_c_access(&node_c, &share_id, &node_b_id, "after A restarted").await?;
    let peers_a = list_share_peers(&node_a, &share_id).await?;
    assert!(
        !contains_peer(&peers_a, &node_b_id),
        "A's revocation of B must survive A's restart: {peers_a}"
    );

    let dir_b = node_b.close_returning_dir().await;
    let node_b = TestNode::start_in(dir_b).await?;
    assert_c_access(&node_c, &share_id, &node_b_id, "after B restarted").await?;

    let dir_c = node_c.close_returning_dir().await;
    let node_c = TestNode::start_in(dir_c).await?;
    assert_c_access(&node_c, &share_id, &node_b_id, "after C restarted").await?;

    node_a.close().await;
    node_b.close().await;
    node_c.close().await;
    Ok(())
}

/// Spec: specs/authorization.md § "Re-Share Transitivity" [AUTH-017]
/// Spec: specs/authorization.md § "Blob-Level Authorization"
///
/// A read-only joiner as a content provider. B joins S read-only and
/// mirrors blob X, re-shares S, and then the owner goes offline. C joins
/// through B's re-share and must still receive X: the bytes come from B, a
/// peer that itself holds only a Read grant.
#[tokio::test(flavor = "multi_thread")]
async fn read_joiner_serves_held_content_after_owner_departs() -> anyhow::Result<()> {
    let content = b"blob served by a read-only joiner".to_vec();

    let node_a = TestNode::start().await?;
    let root_a = tempfile::tempdir()?;
    tokio::fs::write(root_a.path().join("shared.bin"), &content).await?;
    let share = create_share(
        &node_a,
        "three-peer-provider",
        Some(root_a.path().to_str().unwrap()),
    )
    .await?;
    let share_id = share["id"].as_str().unwrap().to_owned();
    wait_for_doc_entry(&node_a, &share_id, "shared.bin").await?;

    let generated = generate_ticket(&node_a, &share_id, "Read").await?;
    let node_b = TestNode::start().await?;
    cross_whitelist(&node_a, &node_b);
    let root_b = tempfile::tempdir()?;
    let (status, joined_b) = join_share_raw(
        &node_b,
        &generated.ticket,
        &generated.entitlement_id,
        Some(root_b.path().to_str().unwrap()),
    )
    .await?;
    assert_eq!(status, StatusCode::OK, "B must join S: {joined_b}");
    wait_for_file(&root_b.path().join("shared.bin"), &content).await?;

    // B re-shares S while the owner is still reachable, then A leaves.
    let (status, reshare) = issue_invite(&node_b, &share_id).await?;
    assert_eq!(
        status,
        StatusCode::OK,
        "current behavior: a Read joiner may re-share S: {reshare}"
    );
    node_a.close().await;

    let node_c = TestNode::start().await?;
    cross_whitelist(&node_b, &node_c);
    let root_c = tempfile::tempdir()?;
    let (status, joined_c) = join_share_raw(
        &node_c,
        reshare["invite"].as_str().unwrap_or_default(),
        reshare["entitlementId"].as_str().unwrap_or_default(),
        Some(root_c.path().to_str().unwrap()),
    )
    .await?;
    assert_eq!(
        status,
        StatusCode::OK,
        "C must join S through B after the owner left: {joined_c}"
    );
    wait_for_file(&root_c.path().join("shared.bin"), &content).await?;

    // The bytes can only have come from B: C is a fresh node and the owner is
    // offline. Content for a synced entry arrives through the iroh-docs
    // downloader before read-sync runs, so the transfer is not attributed on
    // the download-stats tracker.
    let hash = file_hash(&node_b, &share_id, "shared.bin").await?;
    assert!(
        node_c.state.blobs.get_bytes(hash).await.is_ok(),
        "C must hold the blob it mirrored"
    );
    let providers = node_c
        .state
        .content_providers
        .providers_for(&share_id, &hash.to_string())
        .await;
    assert_eq!(
        providers,
        vec![node_b.state.our_node_id.clone()],
        "C must know B as the only provider of X"
    );

    node_b.close().await;
    node_c.close().await;
    Ok(())
}

/// Spec: specs/authorization.md § "Re-Share Transitivity" [AUTH-018]
/// Spec: specs/authorization.md § "Blob-Level Authorization"
///
/// The negative half: a peer that completed the QUIC handshake but holds
/// no grant is refused both at the authorization gate and on the wire, by the
/// owner and by a read-only joiner that stores the same blob.
#[tokio::test(flavor = "multi_thread")]
async fn unauthorized_peer_is_refused_by_owner_and_read_joiner() -> anyhow::Result<()> {
    let content = b"blob the outsider must never receive".to_vec();

    let node_a = TestNode::start().await?;
    let root_a = tempfile::tempdir()?;
    tokio::fs::write(root_a.path().join("guarded.bin"), &content).await?;
    let share = create_share(
        &node_a,
        "three-peer-outsider",
        Some(root_a.path().to_str().unwrap()),
    )
    .await?;
    let share_id = share["id"].as_str().unwrap().to_owned();
    wait_for_doc_entry(&node_a, &share_id, "guarded.bin").await?;

    let generated = generate_ticket(&node_a, &share_id, "Read").await?;
    let node_b = TestNode::start().await?;
    cross_whitelist(&node_a, &node_b);
    let root_b = tempfile::tempdir()?;
    let (status, joined_b) = join_share_raw(
        &node_b,
        &generated.ticket,
        &generated.entitlement_id,
        Some(root_b.path().to_str().unwrap()),
    )
    .await?;
    assert_eq!(status, StatusCode::OK, "B must join S: {joined_b}");
    wait_for_file(&root_b.path().join("guarded.bin"), &content).await?;

    // The outsider passes the transport whitelist but holds no grant.
    let outsider = TestNode::start().await?;
    cross_whitelist(&node_a, &outsider);
    cross_whitelist(&node_b, &outsider);
    let hash = file_hash(&node_b, &share_id, "guarded.bin").await?;

    for provider in [&node_a, &node_b] {
        let decision = authorize_blob_access(
            &provider.state.ticket_store,
            &outsider.state.our_node_id,
            &hash,
            &provider.state.blob_share_index,
            &InternalBlobAllowList::new(),
        )
        .await;
        assert!(
            !matches!(decision, BlobAccessDecision::Allow),
            "{} must refuse the ungranted peer, got {decision:?}",
            provider.state.our_node_id
        );
        assert!(
            fetch_blob_from(&outsider, provider, hash).await.is_err(),
            "{} must refuse the blob fetch over QUIC",
            provider.state.our_node_id
        );
        assert!(
            outsider.state.blobs.get_bytes(hash).await.is_err(),
            "the refused blob must not land in the outsider's store"
        );
    }

    node_a.close().await;
    node_b.close().await;
    outsider.close().await;
    Ok(())
}
