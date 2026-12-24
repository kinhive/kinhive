//! Helpers shared by the owned v2 Space integration tests.

use std::path::Path;

use http::StatusCode;
use kinhive_backend::domain::edge_reducer::EdgeCapability;
use kinhive_backend::domain::space_invite::{InviteSource, SpaceInvite};
use kinhive_backend::services::space_v2::{SnapshotFile, SpaceV2Service};
use kinhive_protocol::{ManifestEntry, SignedHead};

use super::issue_ticket_helper::issue_ticket_with_constraints;
use super::share_ticket_flow::{create_share, join_share_raw};
use super::support::TestNode;

/// A node with the v2 creation flag on.
pub async fn owner_with_v2_enabled() -> anyhow::Result<TestNode> {
    let node = TestNode::start().await?;
    node.state.space_v2.set_creation_enabled(true);
    Ok(node)
}

/// Creates an owned v2 Space over the HTTP API and returns its id (hex `K`).
pub async fn v2_share(owner: &TestNode, name: &str) -> anyhow::Result<String> {
    let share = create_share(owner, name, None).await?;
    share["id"]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| anyhow::anyhow!("share create returned no id: {share}"))
}

/// Issues a Read invite for a share over the HTTP API.
///
/// The invite carries a consumer ceiling above one, so a second joiner on the
/// same share is admitted by the re-issued ticket (the single-use default
/// caps the ticket's consumers at one).
pub async fn invite_for(owner: &TestNode, space_id: &str) -> anyhow::Result<(String, String)> {
    let issued =
        issue_ticket_with_constraints(owner, space_id, r#"[{"type":"max_uses","max":8}]"#).await?;
    let invite = issued["invite"]
        .as_str()
        .ok_or_else(|| anyhow::anyhow!("invite create returned no invite: {issued}"))?
        .to_owned();
    let entitlement = issued["entitlementId"]
        .as_str()
        .ok_or_else(|| anyhow::anyhow!("invite create returned no entitlement: {issued}"))?
        .to_owned();
    Ok((invite, entitlement))
}

/// Redeems a Read invite on `holder` with the destination root.
pub async fn join_v2(
    holder: &TestNode,
    owner: &TestNode,
    space_id: &str,
    root: &Path,
) -> anyhow::Result<()> {
    let (invite, entitlement) = invite_for(owner, space_id).await?;
    let (status, body) =
        join_share_raw(holder, &invite, &entitlement, Some(root.to_str().unwrap())).await?;
    anyhow::ensure!(status == StatusCode::OK, "redeem failed ({status}): {body}");
    Ok(())
}

/// Issues a Fetch-only invite string for an owned v2 Space.
pub async fn fetch_only_invite(owner: &TestNode, space_id: &str) -> anyhow::Result<String> {
    let issued = kinhive_backend::services::share_service::issue_ticket(
        &owner.state,
        space_id,
        "Fetch",
        None,
        None,
        1,
        Some(3600),
    )
    .await?;
    let entitlement = issued
        .entitlements
        .first()
        .ok_or_else(|| anyhow::anyhow!("fetch-only ticket issued no entitlement"))?;
    let addr = owner.state.endpoint.addr();
    let invite = SpaceInvite {
        space_id: space_id.to_owned(),
        entitlement_id: entitlement.entitlement_id.clone(),
        source_nodes: vec![InviteSource {
            node_id: owner.state.endpoint.id().to_string(),
            relay_url: addr.relay_urls().next().map(|url| url.to_string()),
            direct_addresses: addr.ip_addrs().map(|addr| addr.to_string()).collect(),
        }],
        edge_capability: EdgeCapability::Read,
        link_expires_at: issued.link_expires_at.clone(),
        engine: Some("v2".to_owned()),
    };
    Ok(invite.to_string_repr())
}

/// Redeems a Fetch-only invite string on `holder`.
pub async fn join_v2_fetch_only(
    holder: &TestNode,
    owner: &TestNode,
    space_id: &str,
    root: Option<&Path>,
) -> anyhow::Result<()> {
    let invite = fetch_only_invite(owner, space_id).await?;
    let (status, body) =
        join_share_raw(holder, &invite, "", root.map(|path| path.to_str().unwrap())).await?;
    anyhow::ensure!(
        status == StatusCode::OK,
        "fetch-only redeem failed ({status}): {body}"
    );
    Ok(())
}

/// One snapshot input file, spooled to disk because the sequencer streams it.
pub fn file(path: &str, content: &[u8]) -> SnapshotFile {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!("kinhive-v2-inputs-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("create snapshot input dir");
    let source = dir.join(format!(
        "{}-{}",
        NEXT.fetch_add(1, Ordering::SeqCst),
        path.replace(['/', '\\'], "_")
    ));
    std::fs::write(&source, content).expect("write snapshot input");
    SnapshotFile {
        path: path.to_owned(),
        source,
        mtime_secs: Some(1_800_000_000),
    }
}

/// The owner's newest signed head from its cached state.
pub fn newest_head(owner: &TestNode, space_id: &str) -> SignedHead {
    owner
        .state
        .space_v2
        .newest_head(space_id)
        .expect("owned space has a head")
}

/// The newest head the node holds for a joined Space.
pub fn held_head(node: &TestNode, space_id: &str) -> SignedHead {
    node.state
        .space_v2
        .space(space_id)
        .and_then(|space| space.runtime.held_head)
        .expect("holder holds a head")
}

/// The node's newest held window for the Space.
pub async fn held_window(node: &TestNode, space_id: &str) -> kinhive_protocol::OwnedWindow {
    node.state
        .ticket_store
        .newest_held_windows()
        .await
        .unwrap()
        .into_iter()
        .filter(|window| window.body().anchor.to_string() == space_id)
        .max_by_key(|window| window.body().epoch)
        .expect("node holds a window for the space")
}

/// Every manifest entry of the Space from the node's cached state.
pub fn entries(
    node: &TestNode,
    space_id: &str,
) -> std::collections::BTreeMap<String, ManifestEntry> {
    node.state
        .space_v2
        .space(space_id)
        .map(|space| space.runtime.entries)
        .unwrap_or_default()
}

/// Raw bytes of a blob in the node's store.
pub async fn blob_bytes(node: &TestNode, hash: &[u8; 32]) -> anyhow::Result<Vec<u8>> {
    use iroh_blobs::Hash;
    let bytes = node
        .state
        .blobs
        .blobs()
        .get_bytes(Hash::from(*hash))
        .await?;
    Ok(bytes.to_vec())
}

/// Sequences `files` on the owner.
pub async fn sequence(
    owner: &TestNode,
    space_id: &str,
    files: &[SnapshotFile],
) -> anyhow::Result<kinhive_backend::services::space_v2::manifest::SequenceOutcome> {
    SpaceV2Service::sequence_snapshot(
        &owner.state,
        space_id,
        files,
        kinhive_backend::services::window_service::now_secs(),
    )
    .await
}

/// Teaches `learner`'s endpoint the `target` node's addresses: with relay
/// discovery off, a connect by `EndpointId` alone resolves only after one
/// address-based connection.
pub async fn learn_peer(learner: &TestNode, target: &TestNode) {
    if let Ok(connection) = learner
        .state
        .endpoint
        .connect(target.state.endpoint.addr(), kinhive_protocol::SPACE_ALPN)
        .await
    {
        connection.close(iroh::endpoint::VarInt::from_u32(0), b"learn");
        // Let the endpoint record the peer's paths.
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
}
