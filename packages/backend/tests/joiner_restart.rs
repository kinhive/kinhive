//! Regression tests: a backend restart must re-establish live doc sync for
//! shares that existed before the restart, on either peer.
//!
//! `import_and_start_sync` starts live sync at redeem time only; without a
//! startup resume the local doc replica freezes after a restart and the
//! mirror loop keeps reading stale entries. Live sync for owned shares is
//! registered when a ticket is issued (`doc.share()`), so an owner restart
//! must re-register its owned spaces or incoming sync requests are rejected
//! and incremental adds and tombstone deletes never reach the joiner.
//!
//! The startup ordering itself (resume doc sync -> rebuild blob share index ->
//! restart workers) is asserted here on the deny-by-default blob path;
//! multi-peer serving coverage is the Story 70 harness gap item (ARCH-010).

mod common;

use std::time::Duration;

use common::peer_auth::cross_whitelist;
use common::share_ticket_flow::{create_share, join_share_raw};
use common::support::{TestNode, wait_until};
use common::ticket_string_helper::{GeneratedTicket, generate_ticket};
use http::StatusCode;
use iroh_docs::store::Query;

/// Spec: specs/sync-reconciliation.md § "Watcher Restoration on Startup" [SYNC-001]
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

    // Startup ordering: the already-shared file must stay fetchable through
    // the deny-by-default blob-index path once the restarted joiner serves
    // again — the startup `rebuild_blob_share_index` feeds it, so an
    // unindexed hash would be denied as unknown.
    let doc_id = share_id.parse::<iroh_docs::NamespaceId>()?;
    let before_hash = node_b
        .state
        .docs
        .open(doc_id)
        .await?
        .ok_or_else(|| anyhow::anyhow!("joiner doc not found after restart"))?
        .get_one(Query::single_latest_per_key().key_exact("file:before.txt"))
        .await?
        .ok_or_else(|| anyhow::anyhow!("before.txt entry missing from the joiner doc"))?
        .content_hash();

    let share_key = kinhive_backend::blob_auth::ShareId::from_share_id(&share_id);
    assert!(
        node_b
            .state
            .blob_share_index
            .shares_for_hash(&before_hash)
            .await
            .contains(&share_key),
        "startup must index the already-shared before.txt before the joiner serves"
    );

    let internal = kinhive_backend::blob_auth::InternalBlobAllowList::new();
    let decision = kinhive_backend::blob_auth::authorize_blob_access(
        &node_a.state.ticket_store,
        &node_b.state.our_node_id,
        &before_hash,
        &node_a.state.blob_share_index,
        &internal,
    )
    .await;
    assert!(
        decision.is_allowed(),
        "the owner must authorize the restarted joiner's fetch of an already-shared file: {decision:?}"
    );

    let (staged, _) = kinhive_backend::sync::multi_source_download::stage_blob_multi_source(
        &node_b.state,
        &share_id,
        &before_hash.to_string(),
    )
    .await?;
    assert_eq!(
        std::fs::read(staged.path()).expect("read staged"),
        b"before",
        "post-restart blob fetch of the already-shared file must return its content"
    );

    // A deletion after the joiner restart must replicate as a tombstone and
    // drop the file from the joiner's mirror root.
    tokio::fs::remove_file(root_a.path().join("before.txt")).await?;
    wait_for_mirror(
        &node_a,
        &node_b,
        &share_id,
        root_b.path(),
        "before.txt",
        false,
        "joiner restart delete",
    )
    .await?;

    Ok(())
}

/// Spec: specs/sync-reconciliation.md § "Watcher Restoration on Startup"
#[tokio::test(flavor = "multi_thread")]
async fn owner_restart_resumes_live_sync_for_existing_share() -> anyhow::Result<()> {
    let node_a = TestNode::start().await?;
    let root_a = tempfile::tempdir()?;
    let node_b = TestNode::start().await?;
    cross_whitelist(&node_a, &node_b);
    let root_b = tempfile::tempdir()?;
    let share_id = share_and_join(
        &node_a,
        &node_b,
        "e2e-owner-restart",
        root_a.path(),
        root_b.path(),
    )
    .await?;

    // Restart the owner on the same data dir.
    let dir_a = node_a.close_returning_dir().await;
    let node_a = TestNode::start_in(dir_a).await?;
    cross_whitelist(&node_a, &node_b);
    let _owner_conn = refresh_owner_addr(&node_b, &node_a, &share_id).await?;

    // An incremental add after the owner restart must reach the joiner.
    tokio::fs::write(root_a.path().join("after.txt"), b"after").await?;
    wait_for_mirror(
        &node_a,
        &node_b,
        &share_id,
        root_b.path(),
        "after.txt",
        true,
        "owner restart",
    )
    .await?;

    // A deletion after the owner restart must replicate as a tombstone and
    // apply on the joiner.
    tokio::fs::remove_file(root_a.path().join("before.txt")).await?;
    wait_for_mirror(
        &node_a,
        &node_b,
        &share_id,
        root_b.path(),
        "before.txt",
        false,
        "owner restart delete",
    )
    .await?;

    node_a.close().await;
    node_b.close().await;
    Ok(())
}

/// Spec: specs/sync-reconciliation.md § "Watcher Restoration on Startup"
#[tokio::test(flavor = "multi_thread")]
async fn owner_restart_heals_live_sync_without_joiner_action() -> anyhow::Result<()> {
    let node_a = TestNode::start().await?;
    let root_a = tempfile::tempdir()?;
    let node_b = TestNode::start().await?;
    cross_whitelist(&node_a, &node_b);
    let root_b = tempfile::tempdir()?;
    let share_id = share_and_join(
        &node_a,
        &node_b,
        "e2e-owner-restart-heal",
        root_a.path(),
        root_b.path(),
    )
    .await?;

    // Restart the owner on a fresh address. The joiner keeps running, is never
    // told about the restart and only learns the new address through address
    // lookup, as n0 discovery resolves a node id on the live hosts.
    let dir_a = node_a.close_returning_dir().await;
    tokio::fs::write(root_a.path().join("during.txt"), b"during").await?;
    let node_a = TestNode::start_in(dir_a).await?;
    cross_whitelist(&node_a, &node_b);
    publish_addr(&node_b, &node_a)?;

    tokio::fs::write(root_a.path().join("after.txt"), b"after").await?;
    wait_for_mirror_within(
        &node_a,
        &node_b,
        &share_id,
        root_b.path(),
        "after.txt",
        true,
        "owner restart add",
        Duration::from_secs(30),
    )
    .await?;
    wait_for_mirror_within(
        &node_a,
        &node_b,
        &share_id,
        root_b.path(),
        "during.txt",
        true,
        "owner restart stalled add",
        Duration::from_secs(30),
    )
    .await?;

    tokio::fs::remove_file(root_a.path().join("before.txt")).await?;
    wait_for_mirror_within(
        &node_a,
        &node_b,
        &share_id,
        root_b.path(),
        "before.txt",
        false,
        "owner restart delete",
        Duration::from_secs(30),
    )
    .await?;

    node_a.close().await;
    node_b.close().await;
    Ok(())
}

/// Spec: specs/sync-reconciliation.md § "Watcher Restoration on Startup"
#[tokio::test(flavor = "multi_thread")]
async fn both_peers_restart_resumes_live_sync_for_existing_share() -> anyhow::Result<()> {
    let node_a = TestNode::start().await?;
    let root_a = tempfile::tempdir()?;
    let node_b = TestNode::start().await?;
    cross_whitelist(&node_a, &node_b);
    let root_b = tempfile::tempdir()?;
    let share_id = share_and_join(
        &node_a,
        &node_b,
        "e2e-both-restart",
        root_a.path(),
        root_b.path(),
    )
    .await?;

    // Restart both peers on their same data dirs.
    let dir_a = node_a.close_returning_dir().await;
    let dir_b = node_b.close_returning_dir().await;
    let node_a = TestNode::start_in(dir_a).await?;
    let node_b = TestNode::start_in(dir_b).await?;
    cross_whitelist(&node_a, &node_b);
    let _owner_conn = refresh_owner_addr(&node_b, &node_a, &share_id).await?;

    tokio::fs::write(root_a.path().join("after.txt"), b"after").await?;
    wait_for_mirror(
        &node_a,
        &node_b,
        &share_id,
        root_b.path(),
        "after.txt",
        true,
        "both peers restart",
    )
    .await?;

    tokio::fs::remove_file(root_a.path().join("before.txt")).await?;
    wait_for_mirror(
        &node_a,
        &node_b,
        &share_id,
        root_b.path(),
        "before.txt",
        false,
        "both peers restart delete",
    )
    .await?;

    node_a.close().await;
    node_b.close().await;
    Ok(())
}

/// Create a share on `node_a` with one tracked file and mirror it onto
/// `node_b` through an issued Read invite.
async fn share_and_join(
    node_a: &TestNode,
    node_b: &TestNode,
    name: &str,
    root_a: &std::path::Path,
    root_b: &std::path::Path,
) -> anyhow::Result<String> {
    let share = create_share(node_a, name, Some(root_a.to_str().unwrap())).await?;
    let share_id = share["id"].as_str().unwrap().to_owned();
    tokio::fs::write(root_a.join("before.txt"), b"before").await?;
    tokio::time::sleep(Duration::from_secs(3)).await;

    let GeneratedTicket {
        ticket,
        entitlement_id,
    } = generate_ticket(node_a, &share_id, "Read").await?;
    let (status, body) = join_share_raw(
        node_b,
        &ticket,
        &entitlement_id,
        Some(root_b.to_str().unwrap()),
    )
    .await?;
    assert_eq!(status, StatusCode::OK, "join must succeed: {body}");

    wait_until(Duration::from_secs(45), Duration::from_secs(1), || {
        let path = root_b.join("before.txt");
        async move { Ok(path.exists()) }
    })
    .await
    .map_err(|_| anyhow::anyhow!("initial sync did not converge before restart"))?;
    Ok(share_id)
}

/// Wait until the joiner's mirror root shows `file` with the expected
/// presence, failing with both replicas' doc entries for diagnosis.
async fn wait_for_mirror(
    node_a: &TestNode,
    node_b: &TestNode,
    share_id: &str,
    root_b: &std::path::Path,
    file: &str,
    expect_present: bool,
    what: &str,
) -> anyhow::Result<()> {
    wait_for_mirror_within(
        node_a,
        node_b,
        share_id,
        root_b,
        file,
        expect_present,
        what,
        Duration::from_secs(90),
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn wait_for_mirror_within(
    node_a: &TestNode,
    node_b: &TestNode,
    share_id: &str,
    root_b: &std::path::Path,
    file: &str,
    expect_present: bool,
    what: &str,
    timeout: Duration,
) -> anyhow::Result<()> {
    let path = root_b.join(file);
    let converged = wait_until(timeout, Duration::from_secs(1), || {
        let path = path.clone();
        async move { Ok(path.exists() == expect_present) }
    })
    .await;
    if converged.is_err() {
        let owner_entries = doc_file_entries(node_a, share_id).await?;
        let joiner_entries = doc_file_entries(node_b, share_id).await?;
        return Err(anyhow::anyhow!(
            "{what}: live doc sync did not converge on {file} (expect_present={expect_present}); \
             owner doc file entries: {owner_entries:?}; joiner doc file entries: {joiner_entries:?}"
        ));
    }
    Ok(())
}

/// List the `file:` entry keys of a share's doc replica.
async fn doc_file_entries(node: &TestNode, share_id: &str) -> anyhow::Result<Vec<String>> {
    use futures_util::StreamExt;
    let doc_id = share_id.parse::<iroh_docs::NamespaceId>()?;
    let doc = node
        .state
        .docs
        .open(doc_id)
        .await?
        .ok_or_else(|| anyhow::anyhow!("doc not found"))?;
    let stream = doc
        .get_many(Query::single_latest_per_key().key_prefix("file:"))
        .await?;
    tokio::pin!(stream);
    let mut entries = Vec::new();
    while let Some(entry) = stream.next().await {
        entries.push(String::from_utf8_lossy(&entry?.key()[5..]).to_string());
    }
    Ok(entries)
}

/// Point the joiner's live sync at the owner's current socket addresses — the
/// in-test equivalent of address discovery resolving a restarted peer's node id.
///
/// Opens the owner connection first so the doc sync and gossip dials reuse the
/// learned path; the returned connection must stay alive for the peers to keep
/// exchanging updates.
async fn refresh_owner_addr(
    joiner: &TestNode,
    owner: &TestNode,
    share_id: &str,
) -> anyhow::Result<iroh::endpoint::Connection> {
    let doc_id = share_id.parse::<iroh_docs::NamespaceId>()?;
    let doc = joiner
        .state
        .docs
        .open(doc_id)
        .await?
        .ok_or_else(|| anyhow::anyhow!("joiner doc not found"))?;
    let addr = loopback_addr(owner);
    let conn = joiner
        .state
        .endpoint
        .connect(addr.clone(), iroh_docs::ALPN)
        .await?;
    doc.start_sync(vec![addr]).await?;
    Ok(conn)
}

/// Make `target`'s current address resolvable by node id on `resolver`'s
/// endpoint without dialing it or touching any doc.
fn publish_addr(resolver: &TestNode, target: &TestNode) -> anyhow::Result<()> {
    let lookup = iroh::address_lookup::MemoryLookup::new();
    lookup.add_endpoint_info(loopback_addr(target));
    resolver.state.endpoint.address_lookup()?.add(lookup);
    Ok(())
}

/// `node`'s bound sockets as a dialable loopback address.
fn loopback_addr(node: &TestNode) -> iroh::EndpointAddr {
    let mut addr = iroh::EndpointAddr::new(node.state.endpoint.id());
    for socket in node.state.endpoint.bound_sockets() {
        // The bound sockets are wildcard binds; dial them via loopback.
        let ip = match socket.ip() {
            std::net::IpAddr::V4(ip) if ip.is_unspecified() => {
                std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST)
            }
            std::net::IpAddr::V6(ip) if ip.is_unspecified() => {
                std::net::IpAddr::V6(std::net::Ipv6Addr::LOCALHOST)
            }
            ip => ip,
        };
        addr = addr.with_ip_addr(std::net::SocketAddr::new(ip, socket.port()));
    }
    addr
}
