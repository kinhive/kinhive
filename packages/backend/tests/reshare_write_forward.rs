//! Transitive re-share write forward across three peers.
//!
//! A owns Space S. B joins it (read-only or with write access), re-shares it
//! onward with an app-level edge capability, and applies C's writes in its own
//! mirror domain — republishing them into the shared namespace only when its
//! own access is write.
//!
//! Spec: specs/authorization.md § "Transitive Re-Share Write Forward"

mod common;

use std::collections::BTreeSet;
use std::path::Path;
use std::str::FromStr;

use bytes::Bytes;
use common::peer_auth::cross_whitelist;
use common::share_list_query::list_shares;
use common::share_peers_query::list_share_peers;
use common::share_ticket_flow::{create_share, join_share_raw};
use common::support::{TestNode, get_request, json_body, post_json, wait_until};
use common::three_peer::{doc_file_hashes, mirror_tree, wait_for_file, wait_for_staging_drain};
use http::StatusCode;
use iroh_docs::api::protocol::{AddrInfoOptions, ShareMode};
use iroh_docs::store::Query;
use kinhive_backend::domain::edge_reducer::EdgeState;
use kinhive_backend::domain::edge_reducer::{EdgeCapability, EdgeEvent};
use kinhive_backend::domain::space_invite::{InviteSource, SpaceInvite};
use kinhive_backend::protocol::reshare_write::{ReshareWriteResponse, send_write_op};
use kinhive_backend::services::reshare_service::ReshareWriteOp;
use kinhive_backend::services::share_service;
use tower::ServiceExt;

// ── Fixtures ─────────────────────────────────────────────────────────────────

/// Create a share on `owner` rooted at `root`, returning its Space id.
async fn share_on(owner: &TestNode, name: &str, root: &Path) -> anyhow::Result<String> {
    let share = create_share(owner, name, Some(root.to_str().unwrap())).await?;
    Ok(share["id"].as_str().unwrap().to_owned())
}

/// Issue an invite on `node` for `space_id`, optionally offering an edge
/// capability. Returns the HTTP status and the response body.
async fn create_invite(
    node: &TestNode,
    space_id: &str,
    edge_capability: Option<&str>,
) -> anyhow::Result<(StatusCode, serde_json::Value)> {
    let mut body = serde_json::json!({ "spaceId": space_id, "linkTtlSecs": 3600 });
    if let Some(edge) = edge_capability {
        body["edgeCapability"] = serde_json::json!(edge);
    }
    let resp = node
        .app
        .clone()
        .oneshot(post_json("/api/invites/create", body.to_string())?)
        .await?;
    let status = resp.status();
    Ok((status, json_body(resp).await?))
}

/// Claim the invitation's entitlement on `joiner` and sync into `root`.
async fn redeem(
    node: &TestNode,
    invite: &serde_json::Value,
    root: &Path,
) -> anyhow::Result<serde_json::Value> {
    let (status, joined) = join_share_raw(
        node,
        invite["invite"].as_str().unwrap_or_default(),
        invite["entitlementId"].as_str().unwrap_or_default(),
        Some(root.to_str().unwrap()),
    )
    .await?;
    assert_eq!(status, StatusCode::OK, "join must succeed: {joined}");
    Ok(joined)
}

/// Join a Space with a raw Write ticket: the owner's own capability export.
///
/// The production invite path is always read-mode, so this is the only way a
/// node ends up holding write access to a Space it does not own.
async fn join_with_write_access(
    owner: &TestNode,
    joiner: &TestNode,
    space_id: &str,
    root: &Path,
) -> anyhow::Result<()> {
    let namespace = iroh_docs::NamespaceId::from_str(space_id)?;
    let owner_doc = owner
        .state
        .docs
        .open(namespace)
        .await?
        .ok_or_else(|| anyhow::anyhow!("owner has no doc for {space_id}"))?;
    let ticket = owner_doc
        .share(ShareMode::Write, AddrInfoOptions::RelayAndAddresses)
        .await?;

    let doc = joiner.state.docs.import(ticket).await?;
    assert_eq!(doc.id(), namespace);

    // A write joiner owns a per-space author: it is that Space's local write
    // identity, and its presence is what makes upward propagation possible.
    let author = joiner.state.docs.author_create().await?;
    joiner
        .state
        .mirror_state
        .upsert_space_author(space_id, &author.to_string())
        .await?;

    // The joiner records the grant it received from the owner, exactly as the
    // invite redemption path does.
    let owner_id = owner.state.our_node_id.clone();
    let our_id = joiner.state.our_node_id.clone();
    kinhive_backend::event_emitter::emit_strict(
        &joiner.state.ticket_store,
        &[
            kinhive_backend::event_emitter::peer_event(
                &owner_id,
                kinhive_backend::domain::peer_reducer::PeerEvent::GrantCreated {
                    node_id: owner_id.clone(),
                    share_id: space_id.to_string(),
                    capability: "Write".to_string(),
                    entitlement_id: None,
                    grant_id: kinhive_backend::services::window_service::new_grant_id(),
                    epoch: 0,
                },
            ),
            kinhive_backend::event_emitter::trust_event(
                format!("{owner_id}:{our_id}"),
                kinhive_backend::domain::trust_reducer::TrustEvent::SpaceTrustGranted {
                    granter_node_id: owner_id,
                    grantee_node_id: our_id,
                    space_id: space_id.to_string(),
                    capabilities: kinhive_backend::domain::trust_reducer::TrustCaps {
                        can_discover: true,
                        can_sync_from: true,
                    },
                },
            ),
        ],
    )
    .await?;

    tokio::fs::create_dir_all(root).await?;
    share_service::start_bidirectional_sync(
        joiner.state.clone(),
        kinhive_backend::space_id_from_namespace(namespace),
        root.to_path_buf(),
        "reshareWriteForwardTest",
    )
    .await;
    Ok(())
}

/// The transport-level `mode` of `node`'s issued ticket for `space_id`.
async fn issued_mode(node: &TestNode, space_id: &str) -> anyhow::Result<Option<String>> {
    let resp = node
        .app
        .clone()
        .oneshot(get_request("/api/tickets/issued")?)
        .await?;
    let body = json_body(resp).await?;
    Ok(body
        .as_array()
        .and_then(|items| items.iter().find(|item| item["shareId"] == space_id))
        .and_then(|item| item["mode"].as_str())
        .map(str::to_owned))
}

/// Publish `content` from `sender` (store + registration, as a writer does)
/// and send a `put` op for it to `recipient`.
async fn publish_and_put(
    sender: &TestNode,
    recipient: &TestNode,
    space_id: &str,
    relative_path: &str,
    content: &[u8],
) -> anyhow::Result<ReshareWriteResponse> {
    let hash = sender
        .state
        .blobs
        .add_bytes(Bytes::from(content.to_vec()))
        .temp_tag()
        .await?
        .hash();
    // Keep the blob alive for the duration of the test.
    sender
        .state
        .blobs
        .tags()
        .set(hash.to_string(), hash)
        .await?;
    sender
        .state
        .blob_share_index
        .register_batch(&[hash], space_id)
        .await;

    let op = ReshareWriteOp::put(
        space_id,
        relative_path,
        &hash.to_string(),
        content.len() as u64,
    );
    send_op(sender, recipient, &op).await
}

async fn send_op(
    sender: &TestNode,
    recipient: &TestNode,
    op: &ReshareWriteOp,
) -> anyhow::Result<ReshareWriteResponse> {
    let addr = iroh::EndpointAddr::from(recipient.state.endpoint.id());
    send_write_op(&sender.state.endpoint, addr, op).await
}

/// The edge this node issued toward `grantee` for `space_id`.
async fn write_edge(
    node: &TestNode,
    space_id: &str,
    grantee: &str,
) -> anyhow::Result<Option<kinhive_backend::domain::edge_reducer::ReshareEdge>> {
    let state: EdgeState = node.state.ticket_store.edge_state().await?;
    Ok(state.write_edge_toward(space_id, grantee).cloned())
}

/// The last event recorded on an edge stream.
async fn last_edge_event(node: &TestNode, edge_id: &str) -> anyhow::Result<EdgeEvent> {
    let stored = node
        .state
        .ticket_store
        .load_stream(&format!("edge:{edge_id}"), None)
        .await?;
    let last = stored
        .last()
        .ok_or_else(|| anyhow::anyhow!("edge {edge_id} has no events"))?;
    Ok(serde_json::from_str(&last.payload)?)
}

/// The author of the space's `file:` entry for `relative_path`, if present.
async fn file_entry_author(
    node: &TestNode,
    space_id: &str,
    relative_path: &str,
) -> anyhow::Result<Option<String>> {
    let namespace = iroh_docs::NamespaceId::from_str(space_id)?;
    let doc = node
        .state
        .docs
        .open(namespace)
        .await?
        .ok_or_else(|| anyhow::anyhow!("doc {space_id} is not open on this node"))?;
    let key = kinhive_backend::doc_keys::file_key(relative_path);
    let entry = doc
        .get_one(Query::single_latest_per_key().key_exact(&key))
        .await?;
    Ok(entry.map(|entry| entry.author().to_string()))
}

/// A's peer view: `(peers, sharePeers)` bodies.
async fn owner_views(
    owner: &TestNode,
    space_id: &str,
) -> anyhow::Result<(serde_json::Value, serde_json::Value)> {
    let peers_resp = owner
        .app
        .clone()
        .oneshot(get_request("/api/peers")?)
        .await?;
    let peers = json_body(peers_resp).await?;
    let share_peers = list_share_peers(owner, space_id).await?;
    Ok((peers, share_peers))
}

fn contains_node(view: &serde_json::Value, node_id: &str) -> bool {
    view.as_array()
        .map(|items| items.iter().any(|item| item["peerId"] == node_id))
        .unwrap_or(false)
}

// ── Tests ────────────────────────────────────────────────────────────────────

/// Spec: specs/authorization.md § "Transitive Re-Share Write Forward" [AUTH-032]
/// Spec: specs/authorization.md § "Transitive Re-Share Write Forward" [AUTH-039]
///
/// A read-only joiner grants a downstream peer write access: no ownership
/// check, no namespace secret, and the owner's views never learn about the
/// downstream peer.
#[tokio::test(flavor = "multi_thread")]
async fn read_joiner_offers_write_edge_without_reaching_the_owner() -> anyhow::Result<()> {
    let node_a = TestNode::start().await?;
    let root_a = tempfile::tempdir()?;
    let space_id = share_on(&node_a, "reshare-write-edge", root_a.path()).await?;

    let invite_b = create_invite(&node_a, &space_id, None).await?.1;
    let node_b = TestNode::start().await?;
    cross_whitelist(&node_a, &node_b);
    let root_b = tempfile::tempdir()?;
    let joined_b = redeem(&node_b, &invite_b, root_b.path()).await?;
    assert_eq!(joined_b["capability"], "Read", "B joined read-only");

    // B offers C a write edge while holding only Read itself.
    let (status, invite_c) = create_invite(&node_b, &space_id, Some("Write")).await?;
    assert_eq!(
        status,
        StatusCode::OK,
        "re-share must not need ownership: {invite_c}"
    );
    assert_eq!(invite_c["edgeCapability"], "Write");
    let parsed = SpaceInvite::from_string_repr(invite_c["invite"].as_str().unwrap())?;
    assert_eq!(parsed.edge_capability, EdgeCapability::Write);
    assert_eq!(
        parsed.source_nodes.len(),
        1,
        "the re-share names only the re-sharer as a source node"
    );
    assert_eq!(parsed.source_nodes[0].node_id, node_b.state.our_node_id);

    let node_c = TestNode::start().await?;
    cross_whitelist(&node_b, &node_c);
    let root_c = tempfile::tempdir()?;
    let joined_c = redeem(&node_c, &invite_c, root_c.path()).await?;
    assert_eq!(
        joined_c["capability"], "Read",
        "C joins read-only at the transport layer"
    );

    let edge = write_edge(&node_b, &space_id, &node_c.state.our_node_id)
        .await?
        .expect("B bound a write edge toward C");
    assert_eq!(edge.capability, EdgeCapability::Write);
    assert!(edge.active);

    // A's own views never gain C: no grant, no peer entry.
    let (peers, share_peers) = owner_views(&node_a, &space_id).await?;
    assert!(
        !contains_node(&peers, &node_c.state.our_node_id),
        "A must not learn about C through B: {peers}"
    );
    assert!(
        !contains_node(&share_peers, &node_c.state.our_node_id),
        "A's share peers must not carry C: {share_peers}"
    );
    assert!(
        contains_node(&peers, &node_b.state.our_node_id),
        "control: A does know B, its own grantee: {peers}"
    );

    // Each node's view is built from its own grants only: B sees both its
    // upstream grant (A) and its downstream grantee (C).
    let b_peers = list_share_peers(&node_b, &space_id).await?;
    assert!(
        contains_node(&b_peers, &node_a.state.our_node_id),
        "{b_peers}"
    );
    assert!(
        contains_node(&b_peers, &node_c.state.our_node_id),
        "{b_peers}"
    );

    node_a.close().await;
    node_b.close().await;
    node_c.close().await;
    Ok(())
}

/// Spec: specs/authorization.md § "Transitive Re-Share Write Forward" [AUTH-033]
///
/// Without an explicit edge capability an invite offers Read, and no write
/// edge exists for the joiner.
#[tokio::test(flavor = "multi_thread")]
async fn re_share_invite_defaults_to_a_read_edge() -> anyhow::Result<()> {
    let node_a = TestNode::start().await?;
    let root_a = tempfile::tempdir()?;
    let space_id = share_on(&node_a, "reshare-default-read", root_a.path()).await?;

    // The owner's own invite defaults to Read too, and the transport ticket is
    // read-mode either way.
    let (status, invite) = create_invite(&node_a, &space_id, None).await?;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(invite["edgeCapability"], "Read");
    assert_eq!(
        issued_mode(&node_a, &space_id).await?.as_deref(),
        Some("Read")
    );

    let node_b = TestNode::start().await?;
    cross_whitelist(&node_a, &node_b);
    let root_b = tempfile::tempdir()?;
    redeem(&node_b, &invite, root_b.path()).await?;

    assert!(
        node_b
            .state
            .ticket_store
            .edge_state()
            .await?
            .active_edges()
            .count()
            == 0,
        "a Read invite records no write edge"
    );

    node_a.close().await;
    node_b.close().await;
    Ok(())
}

/// Spec: specs/authorization.md § "Transitive Re-Share Write Forward" [AUTH-034]
///
/// A write op from a peer holding no write edge is refused before it can touch
/// the disk, and the refusal carries a stable code.
#[tokio::test(flavor = "multi_thread")]
async fn write_forward_without_an_active_edge_is_denied_before_disk() -> anyhow::Result<()> {
    let node_a = TestNode::start().await?;
    let root_a = tempfile::tempdir()?;
    let space_id = share_on(&node_a, "reshare-deny", root_a.path()).await?;

    let invite_b = create_invite(&node_a, &space_id, None).await?.1;
    let node_b = TestNode::start().await?;
    cross_whitelist(&node_a, &node_b);
    let root_b = tempfile::tempdir()?;
    redeem(&node_b, &invite_b, root_b.path()).await?;

    // C joins with the default Read invite: no write edge is ever offered.
    let invite_c = create_invite(&node_b, &space_id, None).await?.1;
    let node_c = TestNode::start().await?;
    cross_whitelist(&node_b, &node_c);
    let root_c = tempfile::tempdir()?;
    redeem(&node_c, &invite_c, root_c.path()).await?;

    let response = publish_and_put(&node_c, &node_b, &space_id, "denied.txt", b"nope").await?;
    assert!(!response.ok, "the op must be refused: {response:?}");
    assert_eq!(response.code.as_deref(), Some("noActiveWriteEdge"));
    assert!(
        !root_b.path().join("denied.txt").exists(),
        "a denied op must not reach the disk"
    );

    node_a.close().await;
    node_b.close().await;
    node_c.close().await;
    Ok(())
}

/// Spec: specs/authorization.md § "Transitive Re-Share Write Forward" [AUTH-035]
///
/// With read-only upstream access the downstream write lands in B's own mirror
/// domain, recorded against the edge's provenance author, and never reaches the
/// owner's namespace or root.
#[tokio::test(flavor = "multi_thread")]
async fn downstream_write_stays_in_the_resharers_domain_when_upstream_is_read() -> anyhow::Result<()>
{
    let node_a = TestNode::start().await?;
    let root_a = tempfile::tempdir()?;
    let space_id = share_on(&node_a, "reshare-local-domain", root_a.path()).await?;

    let invite_b = create_invite(&node_a, &space_id, None).await?.1;
    let node_b = TestNode::start().await?;
    cross_whitelist(&node_a, &node_b);
    let root_b = tempfile::tempdir()?;
    redeem(&node_b, &invite_b, root_b.path()).await?;

    let invite_c = create_invite(&node_b, &space_id, Some("Write")).await?.1;
    let node_c = TestNode::start().await?;
    cross_whitelist(&node_b, &node_c);
    let root_c = tempfile::tempdir()?;
    redeem(&node_c, &invite_c, root_c.path()).await?;

    let body = b"downstream bytes";
    let response = publish_and_put(&node_c, &node_b, &space_id, "down/one.txt", body).await?;
    assert!(response.ok, "B admits C's write: {response:?}");
    assert!(
        !response.propagated_upstream,
        "read-only upstream access has no upward path"
    );

    wait_for_file(&root_b.path().join("down/one.txt"), body).await?;
    assert!(
        !root_a.path().join("down/one.txt").exists(),
        "the owner's mirror must not gain the downstream path"
    );
    let owner_entries = doc_file_hashes(&node_a, &space_id).await?;
    assert!(
        !owner_entries.contains_key("down/one.txt"),
        "no file entry may enter the shared namespace: {owner_entries:?}"
    );

    // The change is recorded against the edge's provenance author.
    let edge = write_edge(&node_b, &space_id, &node_c.state.our_node_id)
        .await?
        .expect("edge exists");
    match last_edge_event(&node_b, &edge.edge_id).await? {
        EdgeEvent::DownstreamWriteApplied {
            relative_path,
            author,
            content_hash,
            ..
        } => {
            assert_eq!(relative_path, "down/one.txt");
            assert_eq!(author, edge.provenance_author);
            assert!(content_hash.is_some());
        }
        other => panic!("expected DownstreamWriteApplied, got {other:?}"),
    }

    node_a.close().await;
    node_b.close().await;
    node_c.close().await;
    Ok(())
}

/// Spec: specs/authorization.md § "Transitive Re-Share Write Forward" [AUTH-034]
///
/// Revoking the edge closes the channel immediately: the very next op from the
/// same peer is refused, and the file it named never appears.
#[tokio::test(flavor = "multi_thread")]
async fn revoked_write_edge_stops_the_next_op() -> anyhow::Result<()> {
    let node_a = TestNode::start().await?;
    let root_a = tempfile::tempdir()?;
    let space_id = share_on(&node_a, "reshare-revoke-edge", root_a.path()).await?;

    let invite_b = create_invite(&node_a, &space_id, None).await?.1;
    let node_b = TestNode::start().await?;
    cross_whitelist(&node_a, &node_b);
    let root_b = tempfile::tempdir()?;
    redeem(&node_b, &invite_b, root_b.path()).await?;

    let invite_c = create_invite(&node_b, &space_id, Some("Write")).await?.1;
    let node_c = TestNode::start().await?;
    cross_whitelist(&node_b, &node_c);
    let root_c = tempfile::tempdir()?;
    redeem(&node_c, &invite_c, root_c.path()).await?;

    let first = publish_and_put(&node_c, &node_b, &space_id, "before-revoke.txt", b"one").await?;
    assert!(
        first.ok,
        "the edge admits writes before it is revoked: {first:?}"
    );

    let edge = write_edge(&node_b, &space_id, &node_c.state.our_node_id)
        .await?
        .expect("edge exists");
    kinhive_backend::services::reshare_service::revoke_reshare_edge(&node_b.state, &edge.edge_id)
        .await?;

    let second = publish_and_put(&node_c, &node_b, &space_id, "after-revoke.txt", b"two").await?;
    assert!(!second.ok, "a revoked edge admits nothing: {second:?}");
    assert_eq!(second.code.as_deref(), Some("noActiveWriteEdge"));
    assert!(
        !root_b.path().join("after-revoke.txt").exists(),
        "the refused op leaves no file behind"
    );

    node_a.close().await;
    node_b.close().await;
    node_c.close().await;
    Ok(())
}

/// Spec: specs/authorization.md § "Transitive Re-Share Write Forward" [AUTH-043]
///
/// Revoking the grant behind a write edge closes that edge in the same batch:
/// the very next op from the revoked peer is refused with
/// `NoActiveWriteEdge`, nothing appears in the re-sharer's mirror, and nothing
/// is republished into the shared namespace.
#[tokio::test(flavor = "multi_thread")]
async fn revoking_the_grant_revokes_the_edge_it_issued() -> anyhow::Result<()> {
    let node_a = TestNode::start().await?;
    let root_a = tempfile::tempdir()?;
    let space_id = share_on(&node_a, "reshare-revoke-grant", root_a.path()).await?;

    // B holds write access upstream, so an applied downstream write would be
    // republished into A's namespace — the case the cascade has to close.
    let node_b = TestNode::start().await?;
    cross_whitelist(&node_a, &node_b);
    let root_b = tempfile::tempdir()?;
    join_with_write_access(&node_a, &node_b, &space_id, root_b.path()).await?;

    let (status, invite_c) = create_invite(&node_b, &space_id, Some("Write")).await?;
    assert_eq!(status, StatusCode::OK, "B offers C a write edge");
    let entitlement_c = invite_c["entitlementId"]
        .as_str()
        .expect("an invite carries its entitlement")
        .to_owned();
    let node_c = TestNode::start().await?;
    cross_whitelist(&node_b, &node_c);
    let root_c = tempfile::tempdir()?;
    redeem(&node_c, &invite_c, root_c.path()).await?;

    let first = publish_and_put(&node_c, &node_b, &space_id, "before-revoke.txt", b"one").await?;
    assert!(
        first.ok,
        "the edge admits writes before the grant is revoked: {first:?}"
    );
    assert!(
        first.propagated_upstream,
        "B's write access republishes the admitted op"
    );

    let edge = write_edge(&node_b, &space_id, &node_c.state.our_node_id)
        .await?
        .expect("B issued a write edge toward C");

    // B revokes the entitlement C claimed: the grant and its edge go together.
    let resp = node_b
        .app
        .clone()
        .oneshot(post_json(
            "/api/entitlements/revoke",
            serde_json::json!({ "entitlementId": entitlement_c }).to_string(),
        )?)
        .await?;
    assert_eq!(resp.status(), StatusCode::OK, "B revokes C's entitlement");

    assert!(
        write_edge(&node_b, &space_id, &node_c.state.our_node_id)
            .await?
            .is_none(),
        "the revoked grant must take the edge it was issued with"
    );
    let stream = node_b
        .state
        .ticket_store
        .load_stream(&format!("edge:{}", edge.edge_id), None)
        .await?;
    let recorded: Vec<&str> = stream
        .iter()
        .map(|stored| stored.event_type.as_str())
        .collect();
    assert!(
        recorded.contains(&"EdgeRevoked"),
        "the edge's own stream records the revocation: {recorded:?}"
    );

    let second = publish_and_put(&node_c, &node_b, &space_id, "after-revoke.txt", b"two").await?;
    assert!(!second.ok, "a revoked grant admits nothing: {second:?}");
    assert_eq!(second.code.as_deref(), Some("noActiveWriteEdge"));
    assert!(
        !root_b.path().join("after-revoke.txt").exists(),
        "the refused op leaves no file in the re-sharer's mirror"
    );
    assert!(
        !root_a.path().join("after-revoke.txt").exists(),
        "nothing is republished into the owner's root"
    );
    let owner_entries = doc_file_hashes(&node_a, &space_id).await?;
    assert!(
        !owner_entries.contains_key("after-revoke.txt"),
        "no file entry may enter the shared namespace: {owner_entries:?}"
    );

    node_a.close().await;
    node_b.close().await;
    node_c.close().await;
    Ok(())
}

/// Spec: specs/authorization.md § "Transitive Re-Share Write Forward" [AUTH-038]
///
/// A `put` whose content the receiver cannot obtain is refused rather than
/// applied with missing bytes.
#[tokio::test(flavor = "multi_thread")]
async fn write_op_for_unregistered_content_is_refused() -> anyhow::Result<()> {
    let node_a = TestNode::start().await?;
    let root_a = tempfile::tempdir()?;
    let space_id = share_on(&node_a, "reshare-unknown-content", root_a.path()).await?;

    let invite_b = create_invite(&node_a, &space_id, None).await?.1;
    let node_b = TestNode::start().await?;
    cross_whitelist(&node_a, &node_b);
    let root_b = tempfile::tempdir()?;
    redeem(&node_b, &invite_b, root_b.path()).await?;

    let invite_c = create_invite(&node_b, &space_id, Some("Write")).await?.1;
    let node_c = TestNode::start().await?;
    cross_whitelist(&node_b, &node_c);
    let root_c = tempfile::tempdir()?;
    redeem(&node_c, &invite_c, root_c.path()).await?;

    // A hash nobody published and nobody registered.
    let unknown = iroh_blobs::Hash::new(b"never published anywhere");
    let op = ReshareWriteOp::put(&space_id, "ghost.txt", &unknown.to_string(), 5);
    let response = send_op(&node_c, &node_b, &op).await?;

    assert!(
        !response.ok,
        "unobtainable content must be refused: {response:?}"
    );
    assert_eq!(response.code.as_deref(), Some("contentUnavailable"));
    assert!(
        !root_b.path().join("ghost.txt").exists(),
        "a refused op leaves no file behind"
    );

    node_a.close().await;
    node_b.close().await;
    node_c.close().await;
    Ok(())
}

/// Spec: specs/authorization.md § "Transitive Re-Share Write Forward" [AUTH-036]
///
/// With write access upstream, B republishes the downstream change authored by
/// its own per-space author; the owner never sees the downstream writer.
#[tokio::test(flavor = "multi_thread")]
async fn downstream_write_is_republished_as_the_resharers_own_author() -> anyhow::Result<()> {
    let node_a = TestNode::start().await?;
    let root_a = tempfile::tempdir()?;
    let space_id = share_on(&node_a, "reshare-upstream-write", root_a.path()).await?;

    let node_b = TestNode::start().await?;
    cross_whitelist(&node_a, &node_b);
    let root_b = tempfile::tempdir()?;
    join_with_write_access(&node_a, &node_b, &space_id, root_b.path()).await?;

    let invite_c = create_invite(&node_b, &space_id, Some("Write")).await?.1;
    let node_c = TestNode::start().await?;
    cross_whitelist(&node_b, &node_c);
    let root_c = tempfile::tempdir()?;
    redeem(&node_c, &invite_c, root_c.path()).await?;

    let body = b"republished bytes";
    let response = publish_and_put(&node_c, &node_b, &space_id, "up/one.txt", body).await?;
    assert!(response.ok, "B admits C's write: {response:?}");
    assert!(
        response.propagated_upstream,
        "write upstream access republishes the change"
    );

    wait_for_file(&root_b.path().join("up/one.txt"), body).await?;
    wait_for_file(&root_a.path().join("up/one.txt"), body).await?;

    let author_b = node_b
        .state
        .mirror_state
        .get_space_author(&space_id)
        .await?
        .expect("B holds a per-space author");
    let entry_author = file_entry_author(&node_a, &space_id, "up/one.txt")
        .await?
        .expect("A's replica carries the entry");
    assert_eq!(
        entry_author, author_b,
        "the entry must be authored by B's per-space author"
    );
    assert_ne!(
        entry_author, node_c.state.our_node_id,
        "C's identity must never appear in the shared namespace"
    );

    node_a.close().await;
    node_b.close().await;
    node_c.close().await;
    Ok(())
}

/// Spec: specs/authorization.md § "Transitive Re-Share Write Forward" [AUTH-037]
///
/// Revoking B's upstream access never reaches the edge B issued: it survives
/// the enforcement sweep and a restart, and still admits C's writes.
#[tokio::test(flavor = "multi_thread")]
async fn revoking_the_upstream_peer_leaves_the_downstream_edge_active() -> anyhow::Result<()> {
    let node_a = TestNode::start().await?;
    let root_a = tempfile::tempdir()?;
    let space_id = share_on(&node_a, "reshare-revoke", root_a.path()).await?;

    let invite_b = create_invite(&node_a, &space_id, None).await?.1;
    let node_b = TestNode::start().await?;
    cross_whitelist(&node_a, &node_b);
    let root_b = tempfile::tempdir()?;
    redeem(&node_b, &invite_b, root_b.path()).await?;

    let invite_c = create_invite(&node_b, &space_id, Some("Write")).await?.1;
    let node_c = TestNode::start().await?;
    cross_whitelist(&node_b, &node_c);
    let root_c = tempfile::tempdir()?;
    redeem(&node_c, &invite_c, root_c.path()).await?;

    let edge = write_edge(&node_b, &space_id, &node_c.state.our_node_id)
        .await?
        .expect("edge exists before the revocation");

    // A revokes B: B loses its upstream grant on A only.
    let resp = node_a
        .app
        .clone()
        .oneshot(post_json(
            "/api/peers/revoke",
            serde_json::json!({ "peerId": node_b.state.our_node_id }).to_string(),
        )?)
        .await?;
    assert_eq!(resp.status(), StatusCode::OK);
    let revoked = json_body(resp).await?;
    assert_eq!(revoked["revoked"], true, "A revoked B: {revoked}");

    // The downstream edge is untouched by an upstream revocation.
    assert!(
        write_edge(&node_b, &space_id, &node_c.state.our_node_id)
            .await?
            .is_some(),
        "revocation must not cascade to the edge B issued"
    );

    // ... and it still admits C's writes.
    let response = publish_and_put(
        &node_c,
        &node_b,
        &space_id,
        "after-revoke.txt",
        b"still here",
    )
    .await?;
    assert!(response.ok, "C's write still lands on B: {response:?}");
    wait_for_file(&root_b.path().join("after-revoke.txt"), b"still here").await?;

    // The edge is event-sourced, so it survives a restart of the re-sharer.
    let dir_b = node_b.close_returning_dir().await;
    let node_b = TestNode::start_in(dir_b).await?;
    let edge_after_restart = write_edge(&node_b, &space_id, &node_c.state.our_node_id)
        .await?
        .expect("edge survives restart");
    assert_eq!(edge_after_restart.edge_id, edge.edge_id);
    assert!(edge_after_restart.active);

    node_a.close().await;
    node_b.close().await;
    node_c.close().await;
    Ok(())
}

/// An invite with every field populated: the permitted key set, read off the
/// type instead of spelled out as strings.
///
/// The fixture names every field of `SpaceInvite`, so adding a field to the
/// struct breaks this fixture at compile time — the author has to look at the
/// wire contract before the field can ship.
fn invite_with_every_field() -> SpaceInvite {
    SpaceInvite {
        space_id: "space".into(),
        entitlement_id: "entitlement".into(),
        source_nodes: vec![InviteSource {
            node_id: "node".into(),
            relay_url: None,
            direct_addresses: Vec::new(),
        }],
        edge_capability: EdgeCapability::Write,
        link_expires_at: Some("2026-01-01T00:00:00Z".into()),
        engine: Some("v2".into()),
    }
}

/// The same invite with its optional fields unset: the keys every invite must
/// carry whatever its optional fields.
fn invite_with_optional_fields_unset() -> SpaceInvite {
    SpaceInvite {
        space_id: "space".into(),
        entitlement_id: "entitlement".into(),
        source_nodes: vec![InviteSource {
            node_id: "node".into(),
            relay_url: None,
            direct_addresses: Vec::new(),
        }],
        edge_capability: EdgeCapability::Write,
        link_expires_at: None,
        engine: None,
    }
}

/// The top-level keys an invite of this shape serializes to.
fn invite_keys(invite: &SpaceInvite) -> BTreeSet<String> {
    serde_json::to_value(invite)
        .expect("an invite serializes to a JSON object")
        .as_object()
        .expect("an invite serializes to a JSON object")
        .keys()
        .cloned()
        .collect()
}

/// Spec: specs/authorization.md § "Transitive Re-Share Write Forward" [AUTH-040]
///
/// Every re-share ticket is read-mode at the transport layer, even when the
/// minter holds write access and offers a write edge.
#[tokio::test(flavor = "multi_thread")]
async fn every_re_share_ticket_is_read_mode_at_the_transport_layer() -> anyhow::Result<()> {
    let node_a = TestNode::start().await?;
    let root_a = tempfile::tempdir()?;
    let space_id = share_on(&node_a, "reshare-read-mode", root_a.path()).await?;

    // The owner itself: a write-capable node handing out a write edge.
    let (status, owner_invite) = create_invite(&node_a, &space_id, Some("Write")).await?;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(owner_invite["edgeCapability"], "Write");
    assert_eq!(
        issued_mode(&node_a, &space_id).await?.as_deref(),
        Some("Read"),
        "the ticket stays read-mode even for a write-capable minter"
    );

    // A read-only joiner offering write onward: still read-mode.
    let node_b = TestNode::start().await?;
    cross_whitelist(&node_a, &node_b);
    let root_b = tempfile::tempdir()?;
    redeem(&node_b, &owner_invite, root_b.path()).await?;
    let (status, reshare) = create_invite(&node_b, &space_id, Some("Write")).await?;
    assert_eq!(status, StatusCode::OK, "{reshare}");
    assert_eq!(
        issued_mode(&node_b, &space_id).await?.as_deref(),
        Some("Read")
    );

    // The invite payload carries identifiers and an edge capability — no key
    // material, and no field that could carry a namespace secret. The permitted
    // set is an allow-list rather than an exact expectation, so a new field
    // fails here by name until it has been reviewed.
    let parsed = SpaceInvite::from_string_repr(reshare["invite"].as_str().unwrap())?;
    let json = serde_json::to_value(&parsed)?;
    let object = json
        .as_object()
        .expect("an invite serializes to a JSON object");

    let permitted = invite_keys(&invite_with_every_field());
    let mut unexpected: Vec<&str> = object
        .keys()
        .map(String::as_str)
        .filter(|key| !permitted.contains(*key))
        .collect();
    unexpected.sort_unstable();
    assert!(
        unexpected.is_empty(),
        "invite carries keys outside the permitted set {unexpected:?}: \
         review each for key material or a namespace secret before allowing it"
    );

    let required = invite_keys(&invite_with_optional_fields_unset());
    let missing: Vec<&str> = required
        .iter()
        .map(String::as_str)
        .filter(|key| !object.contains_key(*key))
        .collect();
    assert!(
        missing.is_empty(),
        "invite is missing required keys {missing:?}"
    );

    assert_eq!(parsed.edge_capability, EdgeCapability::Write);
    assert_eq!(parsed.space_id, space_id);

    // The share list keeps reporting the joiner's read-only capability.
    let shares = list_shares(&node_b).await?;
    let listed = shares
        .as_array()
        .and_then(|items| items.iter().find(|item| item["id"] == space_id))
        .and_then(|item| item["capability"].as_str())
        .map(str::to_owned);
    assert_eq!(listed.as_deref(), Some("Read"));

    node_a.close().await;
    node_b.close().await;
    Ok(())
}

/// Guard: the mirror tree of a read-only joiner stays exactly what its writes
/// produced — no partially applied paths. Kept separate so a timeout names the
/// right failure.
#[tokio::test(flavor = "multi_thread")]
async fn applied_downstream_write_is_whole_and_complete() -> anyhow::Result<()> {
    let node_a = TestNode::start().await?;
    let root_a = tempfile::tempdir()?;
    let space_id = share_on(&node_a, "reshare-whole-write", root_a.path()).await?;

    let invite_b = create_invite(&node_a, &space_id, None).await?.1;
    let node_b = TestNode::start().await?;
    cross_whitelist(&node_a, &node_b);
    let root_b = tempfile::tempdir()?;
    redeem(&node_b, &invite_b, root_b.path()).await?;

    let invite_c = create_invite(&node_b, &space_id, Some("Write")).await?.1;
    let node_c = TestNode::start().await?;
    cross_whitelist(&node_b, &node_c);
    let root_c = tempfile::tempdir()?;
    redeem(&node_c, &invite_c, root_c.path()).await?;

    publish_and_put(
        &node_c,
        &node_b,
        &space_id,
        "nested/dir/file.txt",
        b"complete",
    )
    .await?;
    wait_for_file(&root_b.path().join("nested/dir/file.txt"), b"complete").await?;
    wait_until(
        std::time::Duration::from_secs(10),
        std::time::Duration::from_millis(100),
        || async { Ok(mirror_tree(root_b.path())?.len() == 1) },
    )
    .await?;
    assert_eq!(mirror_tree(root_b.path())?.len(), 1);
    wait_for_staging_drain(root_b.path()).await?;

    node_a.close().await;
    node_b.close().await;
    node_c.close().await;
    Ok(())
}

/// Spec: specs/sync-reconciliation.md § "Peer Path Safety" [DOC-KEY-006]
/// Spec: specs/authorization.md § "Transitive Re-Share Write Forward" [AUTH-035]
///
/// Downstream write-forward operations (`put` and `delete`) must materialize
/// through `SafeRoot` handle-bound containment rather than raw path-based I/O,
/// so a symlink inside the re-sharer's mirror root can never redirect a
/// downstream peer's write or delete to a file outside the mirror root.
#[tokio::test(flavor = "multi_thread")]
async fn downstream_write_and_delete_refuse_symlink_escape() -> anyhow::Result<()> {
    let node_a = TestNode::start().await?;
    let root_a = tempfile::tempdir()?;
    let space_id = share_on(&node_a, "reshare-symlink-containment", root_a.path()).await?;

    let invite_b = create_invite(&node_a, &space_id, None).await?.1;
    let node_b = TestNode::start().await?;
    cross_whitelist(&node_a, &node_b);
    let root_b = tempfile::tempdir()?;
    redeem(&node_b, &invite_b, root_b.path()).await?;

    let invite_c = create_invite(&node_b, &space_id, Some("Write")).await?.1;
    let node_c = TestNode::start().await?;
    cross_whitelist(&node_b, &node_c);
    let root_c = tempfile::tempdir()?;
    redeem(&node_c, &invite_c, root_c.path()).await?;

    // Victim directory outside B's mirror root with a sensitive file.
    let outside = tempfile::tempdir()?;
    let victim_put = outside.path().join("escaped.txt");
    let victim_del = outside.path().join("keep.txt");
    std::fs::write(&victim_del, b"outside data that must survive")?;

    // Symlinked directory and symlinked file inside B's mirror root pointing outside.
    std::os::unix::fs::symlink(outside.path(), root_b.path().join("escape_dir"))?;
    std::os::unix::fs::symlink(&victim_del, root_b.path().join("escape_file.txt"))?;

    let put_through_dir = publish_and_put(
        &node_c,
        &node_b,
        &space_id,
        "escape_dir/escaped.txt",
        b"attacker payload",
    )
    .await?;
    assert!(
        !put_through_dir.ok,
        "downstream put through a symlinked parent must be refused: {put_through_dir:?}"
    );
    assert!(
        !victim_put.exists(),
        "nothing outside the mirror root may be created"
    );

    let put_onto_link = publish_and_put(
        &node_c,
        &node_b,
        &space_id,
        "escape_file.txt",
        b"overwrite attempt",
    )
    .await?;
    assert!(
        !put_onto_link.ok,
        "downstream put onto a symlink target must be refused: {put_onto_link:?}"
    );
    assert_eq!(
        std::fs::read(&victim_del)?,
        b"outside data that must survive",
        "outside target of a symlink must not be modified"
    );

    let del_through_dir = send_op(
        &node_c,
        &node_b,
        &ReshareWriteOp::delete(&space_id, "escape_dir/keep.txt"),
    )
    .await?;
    assert!(
        !del_through_dir.ok,
        "downstream delete through a symlinked parent must be refused: {del_through_dir:?}"
    );
    assert_eq!(
        std::fs::read(&victim_del)?,
        b"outside data that must survive",
        "outside file must survive a delete through a symlinked parent"
    );

    let del_onto_link = send_op(
        &node_c,
        &node_b,
        &ReshareWriteOp::delete(&space_id, "escape_file.txt"),
    )
    .await?;
    assert!(
        !del_onto_link.ok,
        "downstream delete of a symlink target must be refused: {del_onto_link:?}"
    );
    assert!(
        root_b
            .path()
            .join("escape_file.txt")
            .symlink_metadata()
            .is_ok(),
        "refused delete must not unlink the symlink either"
    );

    node_a.close().await;
    node_b.close().await;
    node_c.close().await;
    Ok(())
}

/// Spec: specs/sync-reconciliation.md § "Peer Path Safety" [DOC-KEY-007]
///
/// Downstream `put` creates a fresh inode via atomic temp+rename rather than
/// writing through an existing hardlink to a file outside the mirror root.
#[tokio::test(flavor = "multi_thread")]
async fn downstream_put_never_writes_through_outside_hardlink() -> anyhow::Result<()> {
    let node_a = TestNode::start().await?;
    let root_a = tempfile::tempdir()?;
    let space_id = share_on(&node_a, "reshare-hardlink-containment", root_a.path()).await?;

    let invite_b = create_invite(&node_a, &space_id, None).await?.1;
    let node_b = TestNode::start().await?;
    cross_whitelist(&node_a, &node_b);
    let root_b = tempfile::tempdir()?;
    redeem(&node_b, &invite_b, root_b.path()).await?;

    let invite_c = create_invite(&node_b, &space_id, Some("Write")).await?.1;
    let node_c = TestNode::start().await?;
    cross_whitelist(&node_b, &node_c);
    let root_c = tempfile::tempdir()?;
    redeem(&node_c, &invite_c, root_c.path()).await?;

    let outside = tempfile::tempdir()?;
    let outside_file = outside.path().join("shared_inode.txt");
    std::fs::write(&outside_file, b"original outside content")?;
    std::fs::hard_link(&outside_file, root_b.path().join("linked.txt"))?;

    let put_res = publish_and_put(
        &node_c,
        &node_b,
        &space_id,
        "linked.txt",
        b"updated mirror content",
    )
    .await?;
    assert!(
        put_res.ok,
        "atomic replace over hardlinked mirror entry must succeed: {put_res:?}"
    );
    assert_eq!(
        std::fs::read(&outside_file)?,
        b"original outside content",
        "outside hardlink target must never be modified through"
    );
    assert_eq!(
        std::fs::read(root_b.path().join("linked.txt"))?,
        b"updated mirror content",
        "mirror entry holds the new content on a fresh inode"
    );

    node_a.close().await;
    node_b.close().await;
    node_c.close().await;
    Ok(())
}

/// A zero-byte `put` over an existing non-empty file must truncate it, and the
/// declared-size check must not silently skip.
///
/// Spec: specs/authorization.md § "Transitive Re-Share Write Forward" [AUTH-038]
#[tokio::test(flavor = "multi_thread")]
async fn downstream_put_of_an_empty_file_truncates_the_existing_one() -> anyhow::Result<()> {
    let node_a = TestNode::start().await?;
    let root_a = tempfile::tempdir()?;
    let space_id = share_on(&node_a, "reshare-empty-put", root_a.path()).await?;

    let invite_b = create_invite(&node_a, &space_id, None).await?.1;
    let node_b = TestNode::start().await?;
    cross_whitelist(&node_a, &node_b);
    let root_b = tempfile::tempdir()?;
    redeem(&node_b, &invite_b, root_b.path()).await?;

    let invite_c = create_invite(&node_b, &space_id, Some("Write")).await?.1;
    let node_c = TestNode::start().await?;
    cross_whitelist(&node_b, &node_c);
    let root_c = tempfile::tempdir()?;
    redeem(&node_c, &invite_c, root_c.path()).await?;

    let first =
        publish_and_put(&node_c, &node_b, &space_id, "shrinks.txt", b"full content").await?;
    assert!(first.ok, "the non-empty put must land: {first:?}");
    wait_for_file(&root_b.path().join("shrinks.txt"), b"full content").await?;

    let empty = publish_and_put(&node_c, &node_b, &space_id, "shrinks.txt", b"").await?;
    assert!(empty.ok, "the empty put must land: {empty:?}");
    wait_until(
        std::time::Duration::from_secs(10),
        std::time::Duration::from_millis(100),
        || async {
            let len = std::fs::metadata(root_b.path().join("shrinks.txt"))
                .map(|m| m.len())
                .unwrap_or(u64::MAX);
            Ok(len == 0)
        },
    )
    .await?;

    node_a.close().await;
    node_b.close().await;
    node_c.close().await;
    Ok(())
}

/// A downstream `put` and `delete` under a directory materialized as a
/// collision alias must resolve through `resolve_wire_path` into the aliased
/// directory without creating a second plain wire directory (#426).
///
/// Spec: specs/sync-reconciliation.md § "Peer Path Safety" [DOC-KEY-010]
#[tokio::test(flavor = "multi_thread")]
async fn downstream_put_and_delete_resolve_through_aliased_parent_directory() -> anyhow::Result<()>
{
    use kinhive_backend::sync::name_map::CompatEntry;
    use kinhive_backend::sync::{FsCapabilities, LocalNamePolicy, NameMappingReason, NameTarget};

    let node_a = TestNode::start().await?;
    let root_a = tempfile::tempdir()?;
    let space_id = share_on(&node_a, "reshare-aliased-dir", root_a.path()).await?;

    let invite_b = create_invite(&node_a, &space_id, None).await?.1;
    let node_b = TestNode::start().await?;
    cross_whitelist(&node_a, &node_b);
    let root_b = tempfile::tempdir()?;
    redeem(&node_b, &invite_b, root_b.path()).await?;

    node_b.state.mirror_state.set_local_name_policy(
        &space_id,
        LocalNamePolicy::for_target(
            NameTarget::Posix,
            FsCapabilities {
                case_insensitive: true,
                normalization_insensitive: false,
            },
        ),
    );
    let aliased_dir = "docs\u{F000} (case conflict 1)";
    std::fs::create_dir_all(root_b.path().join("DOCS"))?;
    std::fs::create_dir_all(root_b.path().join(aliased_dir))?;
    node_b
        .state
        .mirror_state
        .upsert_name_map(
            &space_id,
            &CompatEntry {
                wire_path: b"docs".to_vec(),
                local_path: Some(aliased_dir.as_bytes().to_vec()),
                reason: NameMappingReason::CaseCollision,
            },
        )
        .await?;

    let invite_c = create_invite(&node_b, &space_id, Some("Write")).await?.1;
    let node_c = TestNode::start().await?;
    cross_whitelist(&node_b, &node_c);
    let root_c = tempfile::tempdir()?;
    redeem(&node_c, &invite_c, root_c.path()).await?;

    let put_res = publish_and_put(&node_c, &node_b, &space_id, "docs/new.txt", b"aliased").await?;
    assert!(put_res.ok, "put into aliased dir must succeed: {put_res:?}");
    assert_eq!(
        std::fs::read(root_b.path().join(aliased_dir).join("new.txt"))?,
        b"aliased"
    );
    assert!(
        !root_b.path().join("docs").exists(),
        "no plain `docs/` directory may be created beside the collision alias"
    );

    let fold_res = publish_and_put(&node_c, &node_b, &space_id, "docs/NEW.txt", b"upper").await?;
    assert!(fold_res.ok, "colliding leaf put must succeed: {fold_res:?}");
    let leaf_alias = "NEW\u{F000} (case conflict 1).txt";
    assert_eq!(
        std::fs::read(root_b.path().join(aliased_dir).join(leaf_alias))?,
        b"upper"
    );
    let rows = node_b.state.mirror_state.list_name_map(&space_id).await?;
    assert!(
        rows.iter().any(|r| r.wire_path == b"docs/NEW.txt"
            && r.local_path.as_deref() == Some(format!("{aliased_dir}/{leaf_alias}").as_bytes())),
        "new leaf alias must be persisted in name_map: {rows:?}"
    );

    let del_res = send_op(
        &node_c,
        &node_b,
        &ReshareWriteOp::delete(&space_id, "docs/new.txt"),
    )
    .await?;
    assert!(
        del_res.ok,
        "delete inside aliased dir must succeed: {del_res:?}"
    );
    assert!(
        !root_b.path().join(aliased_dir).join("new.txt").exists(),
        "delete must remove the file from the aliased directory"
    );

    node_a.close().await;
    node_b.close().await;
    node_c.close().await;
    Ok(())
}
