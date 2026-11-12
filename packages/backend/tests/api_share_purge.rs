//! Share removal contract: `POST /api/shareRemove` releases the Space's own
//! storage — document, rows, blobs — whether or not it is asked to delete the
//! user's files, and the Space stays gone across a backend restart. `purge:
//! true` adds only the deletion of what a joined Space materialized.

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
    let doomed_doc_id = doomed_id.parse::<kinhive_backend::SpaceId>()?;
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
    let doc_id = share_id.parse::<kinhive_backend::SpaceId>()?;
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

// ── Blob reclamation ────────────────────────────────────────────────────────

/// Content hashes the Space's document records, keyed by relative path.
async fn file_hashes(
    node: &TestNode,
    share_id: &str,
) -> anyhow::Result<std::collections::BTreeMap<String, iroh_blobs::Hash>> {
    use futures_util::StreamExt;
    use iroh_docs::store::Query;

    let doc_id = share_id.parse::<iroh_docs::NamespaceId>()?;
    let doc = node
        .state
        .docs
        .open(doc_id)
        .await?
        .ok_or_else(|| anyhow::anyhow!("share {share_id} has no local document"))?;
    let mut hashes = std::collections::BTreeMap::new();
    let stream = doc.get_many(Query::single_latest_per_key()).await?;
    tokio::pin!(stream);
    while let Some(entry) = stream.next().await {
        let entry = entry?;
        if let Some(rel) = kinhive_backend::doc_keys::file_key_payload(entry.key()) {
            hashes.insert(std::str::from_utf8(rel)?.to_owned(), entry.content_hash());
        }
    }
    Ok(hashes)
}

async fn wait_for_file_entry(node: &TestNode, share_id: &str, rel: &str) -> anyhow::Result<()> {
    wait_until(
        Duration::from_secs(30),
        Duration::from_millis(250),
        || async {
            Ok(file_hashes(node, share_id)
                .await
                .map(|hashes| hashes.contains_key(rel))
                .unwrap_or(false))
        },
    )
    .await
}

async fn blob_present(node: &TestNode, hash: iroh_blobs::Hash) -> anyhow::Result<bool> {
    Ok(node.state.blobs.blobs().has(hash).await?)
}

async fn blob_bytes(node: &TestNode, hash: iroh_blobs::Hash) -> anyhow::Result<Vec<u8>> {
    Ok(node.state.blobs.blobs().get_bytes(hash).await?.to_vec())
}

/// Waits until no staged reclamation is left for this node.
async fn wait_for_reclamation(node: &TestNode) -> anyhow::Result<()> {
    wait_until(
        Duration::from_secs(90),
        Duration::from_millis(250),
        || async {
            Ok(node
                .state
                .mirror_state
                .list_pending_reclaim_shares()
                .await?
                .is_empty())
        },
    )
    .await
}

fn dir_bytes(path: &std::path::Path) -> u64 {
    let mut total = 0;
    let mut stack = vec![path.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(metadata) = entry.metadata() else {
                continue;
            };
            if metadata.is_dir() {
                stack.push(entry.path());
            } else {
                total += metadata.len();
            }
        }
    }
    total
}

/// Spec: specs/space-identity.md § "Space Purge" [SPACE-009]
/// Spec: specs/space-identity.md § "Space Purge" [SPACE-010]
#[tokio::test(flavor = "multi_thread")]
async fn purge_reclaims_the_purged_content_and_keeps_the_live_share() -> anyhow::Result<()> {
    let node = TestNode::start().await?;
    let kept_root = tempfile::tempdir()?;
    let doomed_root = tempfile::tempdir()?;

    let kept = create_share(&node, "kept", Some(kept_root.path().to_str().unwrap())).await?;
    let kept_id = kept["id"].as_str().unwrap().to_owned();
    let doomed = create_share(&node, "doomed", Some(doomed_root.path().to_str().unwrap())).await?;
    let doomed_id = doomed["id"].as_str().unwrap().to_owned();

    let kept_content = vec![0xA5u8; 64 * 1024];
    let doomed_content = vec![0x5Au8; 256 * 1024];
    tokio::fs::write(kept_root.path().join("keep.bin"), &kept_content).await?;
    tokio::fs::write(doomed_root.path().join("doomed.bin"), &doomed_content).await?;
    wait_for_file_entry(&node, &kept_id, "keep.bin").await?;
    wait_for_file_entry(&node, &doomed_id, "doomed.bin").await?;

    let kept_hash = file_hashes(&node, &kept_id).await?["keep.bin"];
    let doomed_hash = file_hashes(&node, &doomed_id).await?["doomed.bin"];
    assert!(blob_present(&node, doomed_hash).await?);

    let before = dir_bytes(&node.path().join("blobs"));
    assert_eq!(purge(&node, &doomed_id).await?, StatusCode::OK);
    wait_for_reclamation(&node).await?;
    let after = dir_bytes(&node.path().join("blobs"));
    eprintln!(
        "blob store bytes: {before} before purge, {after} after reclamation ({} B of purged content)",
        doomed_content.len()
    );

    assert!(
        !blob_present(&node, doomed_hash).await?,
        "the purged share's content must leave the blob store"
    );
    assert!(
        after < before,
        "reclamation must shrink the blob store: {before} -> {after}"
    );
    assert!(
        before - after >= doomed_content.len() as u64,
        "reclaimed bytes {} must cover the purged content {}",
        before - after,
        doomed_content.len()
    );
    assert!(blob_present(&node, kept_hash).await?);
    assert_eq!(blob_bytes(&node, kept_hash).await?, kept_content);
    assert!(!doc_is_known(&node, &doomed_id).await?);
    assert!(listed_ids(&node).await?.contains(&kept_id));

    node.close().await;
    Ok(())
}

/// Spec: specs/space-identity.md § "Space Purge" [SPACE-009]
#[tokio::test(flavor = "multi_thread")]
async fn reclamation_never_removes_a_blob_a_live_share_references() -> anyhow::Result<()> {
    let node = TestNode::start().await?;
    let alpha_root = tempfile::tempdir()?;
    let beta_root = tempfile::tempdir()?;
    let doomed_root = tempfile::tempdir()?;

    let alpha = create_share(&node, "alpha", Some(alpha_root.path().to_str().unwrap())).await?;
    let alpha_id = alpha["id"].as_str().unwrap().to_owned();
    let beta = create_share(&node, "beta", Some(beta_root.path().to_str().unwrap())).await?;
    let beta_id = beta["id"].as_str().unwrap().to_owned();
    let doomed = create_share(&node, "doomed", Some(doomed_root.path().to_str().unwrap())).await?;
    let doomed_id = doomed["id"].as_str().unwrap().to_owned();

    let shared_content = vec![0x11u8; 96 * 1024];
    let alpha_content = vec![0x22u8; 48 * 1024];
    let beta_content = vec![0x33u8; 48 * 1024];
    let doomed_content = vec![0x44u8; 96 * 1024];
    tokio::fs::write(alpha_root.path().join("shared.bin"), &shared_content).await?;
    tokio::fs::write(alpha_root.path().join("alpha-only.bin"), &alpha_content).await?;
    tokio::fs::write(beta_root.path().join("shared.bin"), &shared_content).await?;
    tokio::fs::write(beta_root.path().join("beta-only.bin"), &beta_content).await?;
    tokio::fs::write(doomed_root.path().join("shared.bin"), &shared_content).await?;
    tokio::fs::write(doomed_root.path().join("doomed.bin"), &doomed_content).await?;
    wait_for_file_entry(&node, &alpha_id, "shared.bin").await?;
    wait_for_file_entry(&node, &alpha_id, "alpha-only.bin").await?;
    wait_for_file_entry(&node, &beta_id, "shared.bin").await?;
    wait_for_file_entry(&node, &beta_id, "beta-only.bin").await?;
    wait_for_file_entry(&node, &doomed_id, "shared.bin").await?;
    wait_for_file_entry(&node, &doomed_id, "doomed.bin").await?;

    let alpha_hashes = file_hashes(&node, &alpha_id).await?;
    let beta_hashes = file_hashes(&node, &beta_id).await?;
    let doomed_hashes = file_hashes(&node, &doomed_id).await?;
    assert_eq!(
        alpha_hashes["shared.bin"], beta_hashes["shared.bin"],
        "identical content must share one blob hash"
    );
    assert_eq!(
        alpha_hashes["shared.bin"], doomed_hashes["shared.bin"],
        "the purged space must reference the live space's hash"
    );

    assert_eq!(purge(&node, &doomed_id).await?, StatusCode::OK);
    wait_for_reclamation(&node).await?;

    assert!(
        !blob_present(&node, doomed_hashes["doomed.bin"]).await?,
        "the purged share's exclusive content must be reclaimed"
    );
    assert!(
        blob_present(&node, doomed_hashes["shared.bin"]).await?,
        "a purge candidate a live share still references must survive"
    );
    for (path, content) in [
        ("shared.bin", &shared_content),
        ("alpha-only.bin", &alpha_content),
    ] {
        let hash = alpha_hashes[path];
        assert!(
            blob_present(&node, hash).await?,
            "live share alpha lost {path}"
        );
        assert_eq!(&blob_bytes(&node, hash).await?, content);
    }
    for (path, content) in [
        ("shared.bin", &shared_content),
        ("beta-only.bin", &beta_content),
    ] {
        let hash = beta_hashes[path];
        assert!(
            blob_present(&node, hash).await?,
            "live share beta lost {path}"
        );
        assert_eq!(&blob_bytes(&node, hash).await?, content);
    }

    node.close().await;
    Ok(())
}

/// Spec: specs/space-identity.md § "Space Purge" [SPACE-009]
#[tokio::test(flavor = "multi_thread")]
async fn reclamation_keeps_a_blob_held_by_an_in_flight_transfer() -> anyhow::Result<()> {
    let node = TestNode::start().await?;
    let root = tempfile::tempdir()?;
    let share = create_share(&node, "doomed", Some(root.path().to_str().unwrap())).await?;
    let share_id = share["id"].as_str().unwrap().to_owned();
    tokio::fs::write(root.path().join("payload.bin"), vec![0x77u8; 128 * 1024]).await?;
    wait_for_file_entry(&node, &share_id, "payload.bin").await?;
    let hash = file_hashes(&node, &share_id).await?["payload.bin"];

    // A temporary tag is what an in-flight transfer holds on the blob it writes.
    let transfer = node
        .state
        .blobs
        .tags()
        .temp_tag(iroh_blobs::HashAndFormat::raw(hash))
        .await?;

    assert_eq!(purge(&node, &share_id).await?, StatusCode::OK);
    wait_for_reclamation(&node).await?;

    assert!(
        blob_present(&node, hash).await?,
        "a blob held by an in-flight transfer must survive the reclamation"
    );
    drop(transfer);
    node.close().await;
    Ok(())
}

/// Spec: specs/space-identity.md § "Space Purge" [SPACE-010]
#[tokio::test(flavor = "multi_thread")]
async fn staged_reclamation_finishes_after_a_restart() -> anyhow::Result<()> {
    let node = TestNode::start().await?;
    let orphan = node
        .state
        .blobs
        .add_bytes(bytes::Bytes::from_static(&[0x99u8; 128 * 1024]))
        .temp_tag()
        .await?;
    let hash = orphan.hash();
    kinhive_backend::services::blob_reclaim::stage(
        &node.state,
        "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        &[hash],
    )
    .await?;
    assert!(blob_present(&node, hash).await?);

    let dir = node.close_returning_dir().await;
    let node = TestNode::start_in(dir).await?;
    wait_for_reclamation(&node).await?;

    assert!(
        !blob_present(&node, hash).await?,
        "a staged reclamation must finish after a restart"
    );

    node.close().await;
    Ok(())
}

/// Spec: specs/space-identity.md § "Space Purge" [SPACE-009]
#[tokio::test(flavor = "multi_thread")]
async fn purged_share_stays_gone_and_the_kept_share_syncs_after_restart() -> anyhow::Result<()> {
    let node_a = TestNode::start().await?;
    let kept_root = tempfile::tempdir()?;
    let doomed_root = tempfile::tempdir()?;

    let kept = create_share(&node_a, "kept", Some(kept_root.path().to_str().unwrap())).await?;
    let kept_id = kept["id"].as_str().unwrap().to_owned();
    let doomed = create_share(
        &node_a,
        "doomed",
        Some(doomed_root.path().to_str().unwrap()),
    )
    .await?;
    let doomed_id = doomed["id"].as_str().unwrap().to_owned();
    tokio::fs::write(kept_root.path().join("keep.txt"), b"keep").await?;
    tokio::fs::write(
        doomed_root.path().join("doomed.bin"),
        vec![0x5Cu8; 96 * 1024],
    )
    .await?;
    wait_for_file_entry(&node_a, &kept_id, "keep.txt").await?;
    wait_for_file_entry(&node_a, &doomed_id, "doomed.bin").await?;

    let node_b = TestNode::start().await?;
    cross_whitelist(&node_a, &node_b);
    let kept_mirror = tempfile::tempdir()?;
    let doomed_mirror = tempfile::tempdir()?;
    for (share_id, target) in [(&kept_id, &kept_mirror), (&doomed_id, &doomed_mirror)] {
        let ticket = generate_ticket(&node_a, share_id, "Read").await?;
        let (status, body) = join_share_raw(
            &node_b,
            &ticket.ticket,
            &ticket.entitlement_id,
            Some(target.path().to_str().unwrap()),
        )
        .await?;
        assert_eq!(status, StatusCode::OK, "join must succeed: {body}");
    }
    wait_until(Duration::from_secs(45), Duration::from_secs(1), || {
        let kept = kept_mirror.path().join("keep.txt");
        let doomed = doomed_mirror.path().join("doomed.bin");
        async move { Ok(kept.exists() && doomed.exists()) }
    })
    .await?;

    let doomed_hash = file_hashes(&node_b, &doomed_id).await?["doomed.bin"];
    assert_eq!(purge(&node_b, &doomed_id).await?, StatusCode::OK);
    wait_for_reclamation(&node_b).await?;
    assert!(
        !blob_present(&node_b, doomed_hash).await?,
        "a joiner purge must reclaim its local copy of the content"
    );

    let dir = node_b.close_returning_dir().await;
    let node_b = TestNode::start_in(dir).await?;
    assert!(!listed_ids(&node_b).await?.contains(&doomed_id));
    assert!(!doc_is_known(&node_b, &doomed_id).await?);
    assert!(listed_ids(&node_b).await?.contains(&kept_id));
    assert!(
        !blob_present(&node_b, doomed_hash).await?,
        "nothing about the purged space may reappear"
    );
    assert!(!doomed_mirror.path().exists());

    tokio::fs::write(kept_root.path().join("after-restart.txt"), b"still syncing").await?;
    wait_until(Duration::from_secs(60), Duration::from_secs(1), || {
        let path = kept_mirror.path().join("after-restart.txt");
        async move { Ok(path.exists()) }
    })
    .await
    .map_err(|_| anyhow::anyhow!("the kept share stopped syncing after the restart"))?;

    node_a.close().await;
    node_b.close().await;
    Ok(())
}
