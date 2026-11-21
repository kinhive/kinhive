//! Swarm download across three peers.
//!
//! A owns share S and B mirrors it read-only; C redeems both A's invite and
//! B's re-share, so it holds a grant and a trust grant for each of them and
//! the provider registry resolves two providers for every blob in S.
//!
//! Behavior pinned here (recorded in `specs/sync-reconciliation.md`
//! § "Multi-Source Download"): a joined replica stages only `meta:` entries;
//! file content reaches C through `get_bytes_multi_source`, whose
//! registry-backed discovery offers only providers that granted
//! `can_sync_from`, and the provider that served the blob is credited in
//! `DownloadStatsTracker` (SYNC-002). A transfer is whole-blob from one
//! provider and never split across providers (SYNC-005).

mod common;

use std::path::Path;
use std::time::Duration;

use common::peer_auth::cross_whitelist;
use common::share_ticket_flow::{create_share, join_share_raw};
use common::support::{TestNode, json_body, post_json};
use common::three_peer::{
    file_hash, mirror_tree, wait_for_doc_entry, wait_for_file, wait_for_staging_drain,
};
use common::ticket_string_helper::generate_ticket;
use http::StatusCode;
use kinhive_backend::sync::content_discovery::RegistryDiscovery;
use tempfile::TempDir;
use tower::ServiceExt;

/// Three peers on one shared space: the owner (A), a read-only joiner (B) that
/// mirrors it, and a third peer (C) with grants from both.
struct Peers {
    owner: TestNode,
    root_owner: TempDir,
    middle: TestNode,
    root_middle: TempDir,
    last: TestNode,
    root_last: TempDir,
    share_id: String,
}

/// POST /api/invites/create on `node`, returning the invite body.
async fn issue_invite(
    node: &TestNode,
    space_id: &str,
    constraints: Option<&str>,
) -> anyhow::Result<(StatusCode, serde_json::Value)> {
    let mut body = serde_json::json!({ "spaceId": space_id, "linkTtlSecs": 3600 });
    if let Some(constraints) = constraints {
        body["constraints"] = serde_json::from_str(constraints)?;
    }
    let resp = node
        .app
        .clone()
        .oneshot(post_json("/api/invites/create", body.to_string())?)
        .await?;
    let status = resp.status();
    Ok((status, json_body(resp).await?))
}

/// Redeem `invite` on `node` into `root`, asserting success.
async fn redeem(
    node: &TestNode,
    invite: &str,
    entitlement_id: &str,
    root: &Path,
    stage: &str,
) -> anyhow::Result<()> {
    let (status, body) = join_share_raw(
        node,
        invite,
        entitlement_id,
        Some(root.to_str().expect("utf-8 mirror root")),
    )
    .await?;
    assert_eq!(status, StatusCode::OK, "{stage}: {body}");
    Ok(())
}

/// Stand up A (owner), B (read-only joiner mirroring `seed.bin`) and C (which
/// redeems A's invite and then B's re-share).
async fn three_way(seed: &[u8]) -> anyhow::Result<Peers> {
    let owner = TestNode::start().await?;
    let root_owner = tempfile::tempdir()?;
    tokio::fs::write(root_owner.path().join("seed.bin"), seed).await?;
    let share = create_share(
        &owner,
        "three-peer-swarm",
        Some(root_owner.path().to_str().expect("utf-8 owner root")),
    )
    .await?;
    let share_id = share["id"].as_str().unwrap().to_owned();
    wait_for_doc_entry(&owner, &share_id, "seed.bin").await?;

    let middle = TestNode::start().await?;
    cross_whitelist(&owner, &middle);
    let invite_owner = generate_ticket(&owner, &share_id, "Read").await?;
    let root_middle = tempfile::tempdir()?;
    redeem(
        &middle,
        &invite_owner.ticket,
        &invite_owner.entitlement_id,
        root_middle.path(),
        "B must join S",
    )
    .await?;
    wait_for_file(&root_middle.path().join("seed.bin"), seed).await?;

    let last = TestNode::start().await?;
    cross_whitelist(&owner, &last);
    cross_whitelist(&middle, &last);
    let root_last = tempfile::tempdir()?;
    // B's join consumed the single-use ticket, so the re-share that admits C
    // declares a consumer ceiling of two (AUTH-019).
    let (status, invite_c) =
        issue_invite(&owner, &share_id, Some(r#"[{"type":"max_uses","max":2}]"#)).await?;
    assert_eq!(
        status,
        StatusCode::OK,
        "the re-share that admits C must be created: {invite_c}"
    );
    redeem(
        &last,
        invite_c["invite"].as_str().unwrap_or_default(),
        invite_c["entitlementId"].as_str().unwrap_or_default(),
        root_last.path(),
        "C must join S through the owner",
    )
    .await?;
    let (status, reshare) = issue_invite(&middle, &share_id, None).await?;
    assert_eq!(
        status,
        StatusCode::OK,
        "current behavior: a Read joiner may re-share S: {reshare}"
    );
    redeem(
        &last,
        reshare["invite"].as_str().unwrap_or_default(),
        reshare["entitlementId"].as_str().unwrap_or_default(),
        root_last.path(),
        "C must add B as a provider through B's re-share",
    )
    .await?;
    wait_for_file(&root_last.path().join("seed.bin"), seed).await?;

    Ok(Peers {
        owner,
        root_owner,
        middle,
        root_middle,
        last,
        root_last,
        share_id,
    })
}

/// Sorted provider IDs `node` resolves for `hash` in `share_id`.
async fn providers_of(node: &TestNode, share_id: &str, hash: &iroh_blobs::Hash) -> Vec<String> {
    node.state
        .content_providers
        .providers_for(share_id, &hash.to_string())
        .await
}

/// Run one read-sync cycle on `node` for `share_id`.
async fn sync_once(node: &TestNode, share_id: &str, root: &Path) -> anyhow::Result<()> {
    kinhive_backend::services::share_service::sync_read_mirror_once(
        &node.state,
        share_id.parse()?,
        root.to_path_buf(),
    )
    .await
}

/// Drive one swarm download of `payload` published after C joined.
async fn swarm_download(payload: Vec<u8>) -> anyhow::Result<()> {
    let seed = b"seed".to_vec();
    let Peers {
        owner,
        root_owner,
        middle,
        root_middle,
        last,
        root_last,
        share_id,
    } = three_way(&seed).await?;

    tokio::fs::write(root_owner.path().join("swarm.bin"), &payload).await?;
    wait_for_doc_entry(&owner, &share_id, "swarm.bin").await?;
    wait_for_file(&root_middle.path().join("swarm.bin"), &payload).await?;

    // X was published after C joined, so C cannot have held it locally: the
    // delivery necessarily crossed the network.
    let hash = file_hash(&owner, &share_id, "swarm.bin").await?;

    sync_once(&last, &share_id, root_last.path()).await?;

    let tree = mirror_tree(root_last.path())?;
    assert_eq!(
        tree.keys().cloned().collect::<Vec<_>>(),
        vec!["seed.bin".to_string(), "swarm.bin".to_string()],
        "the mirror must hold exactly the two shared files"
    );
    assert_eq!(
        tree.get("swarm.bin"),
        Some(&payload),
        "the downloaded bytes must match the published content"
    );
    assert!(
        last.state.blobs.get_bytes(hash).await.is_ok(),
        "C must end up holding the blob it mirrored"
    );

    let mut expected = vec![
        owner.state.our_node_id.clone(),
        middle.state.our_node_id.clone(),
    ];
    expected.sort();
    assert_eq!(
        providers_of(&last, &share_id, &hash).await,
        expected,
        "both holders of X must be registered as providers on C"
    );

    let mut attributed = 0;
    for provider in &expected {
        if let Some(stats) = last.state.download_stats.stats_for(provider).await {
            attributed += stats.successes;
        }
    }
    let foreign: Vec<_> = last
        .state
        .download_stats
        .all_stats()
        .await
        .into_iter()
        .filter(|s| !expected.contains(&s.provider_id))
        .collect();
    assert!(
        attributed >= 1 && foreign.is_empty(),
        "the share-path transfer of X must be credited to a registered holder, \
         got {attributed} successes and foreign stats {foreign:?}"
    );

    owner.close().await;
    middle.close().await;
    last.close().await;
    Ok(())
}

/// Spec: specs/sync-reconciliation.md § "Content Provider Registry"
/// Spec: specs/sync-reconciliation.md § "Multi-Source Download" [SYNC-002]
///
/// Parallel providers. A and B both hold blob X; C knows both and
/// downloads X through the share stack. The content hash matches and both
/// providers are registered for X.
#[tokio::test(flavor = "multi_thread")]
async fn third_peer_downloads_from_two_registered_providers() -> anyhow::Result<()> {
    swarm_download(vec![7u8; 1024 * 1024]).await
}

/// Spec: specs/sync-reconciliation.md § "Multi-Source Download"
///
/// The ≥32 MiB payload a chunked transfer would need. Heavy case: large
/// blobs run only in the local pre-release run.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "32 MiB payload; large blobs run only in the local pre-release run"]
async fn third_peer_downloads_a_32_mib_blob_from_two_providers() -> anyhow::Result<()> {
    swarm_download(vec![11u8; 32 * 1024 * 1024]).await
}

/// Spec: specs/sync-reconciliation.md § "Multi-Source Download" [SYNC-004]
///
/// Provider loss. The third peer is offline while A publishes X; B
/// mirrors it. A (the publisher and original holder) then departs, and the
/// third peer restarts. The transfer must complete from the surviving
/// provider and leave no partial file in the mirror.
#[tokio::test(flavor = "multi_thread")]
async fn download_completes_from_surviving_provider_after_the_publisher_departs()
-> anyhow::Result<()> {
    let seed = b"seed".to_vec();
    let Peers {
        owner,
        root_owner,
        middle,
        root_middle,
        last,
        root_last,
        share_id,
    } = three_way(&seed).await?;

    let owner_id = owner.state.our_node_id.clone();
    let middle_id = middle.state.our_node_id.clone();
    let seed_hash = file_hash(&owner, &share_id, "seed.bin").await?;
    let mut expected = vec![owner_id, middle_id.clone()];
    expected.sort();
    sync_once(&last, &share_id, root_last.path()).await?;
    let last_ref = &last;
    let share_id_ref: &str = &share_id;
    let registered =
        common::support::wait_until(Duration::from_secs(30), Duration::from_millis(250), || {
            let expected = expected.clone();
            async move { Ok(providers_of(last_ref, share_id_ref, &seed_hash).await == expected) }
        })
        .await;
    assert!(
        registered.is_ok(),
        "the churn step needs both providers registered before either departs, got {:?}",
        providers_of(&last, &share_id, &seed_hash).await
    );

    // The third peer goes offline; its data directory survives the restart.
    let dir_last = last.close_returning_dir().await;

    // A publishes a new blob while the third peer is away; B mirrors it.
    let payload = vec![9u8; 512 * 1024];
    tokio::fs::write(root_owner.path().join("late.bin"), &payload).await?;
    wait_for_doc_entry(&owner, &share_id, "late.bin").await?;
    wait_for_file(&root_middle.path().join("late.bin"), &payload).await?;

    // Only the joiner remains reachable for the transfer.
    owner.close().await;

    let last = TestNode::start_in(dir_last).await?;
    wait_for_file(&root_last.path().join("late.bin"), &payload).await?;

    let tree = mirror_tree(root_last.path())?;
    assert_eq!(
        tree.keys().cloned().collect::<Vec<_>>(),
        vec!["late.bin".to_string(), "seed.bin".to_string()],
        "the transfer must leave no partial file next to the completed one"
    );
    assert_eq!(
        tree.get("late.bin"),
        Some(&payload),
        "the surviving provider must serve the whole blob"
    );
    wait_for_staging_drain(root_last.path()).await?;

    let late_hash = file_hash(&middle, &share_id, "late.bin").await?;
    let providers = providers_of(&last, &share_id, &late_hash).await;
    assert!(
        providers.contains(&middle_id),
        "the surviving provider must still be registered on the restarted peer: {providers:?}"
    );
    assert!(
        middle.state.blobs.get_bytes(late_hash).await.is_ok(),
        "control: the surviving provider holds the blob it served"
    );

    middle.close().await;
    last.close().await;
    Ok(())
}

/// Spec: specs/sync-reconciliation.md § "Multi-Source Download" [FETCH-001]
///
/// Revoked provider. C holds a grant from each holder, so A and B are both
/// registered holders of X and both are trusted before the revocation. Revoking
/// B drops it from the trusted set while A stays, and X still arrives: the
/// download completes from the surviving provider.
///
/// The revocation runs through `POST /api/peers/revoke`, the shipped path that
/// emits `SpaceTrustRevoked` on `trust:<revoked>:<us>` — the stream
/// `RegistryDiscovery::grants_sync_from` reads. Two neighbouring paths do not
/// reach it: `trust_service::revoke_trust` writes the *granter's* direction
/// (`trust:<us>:<grantee>`), and `POST /api/peers/revokeShare` emits no trust
/// event at all even though `specs/authorization.md` § "Per-Share Peer
/// Revocation" says it does (tracked separately; the swarm scenario needs the
/// trust row gone, so it uses the path that removes it).
///
/// The registry is not pruned by a revocation (`remove_provider` has no
/// production caller), so B stays a registered holder of X. Asserting that
/// beside the narrowed trusted set is what proves the trust filter — not a
/// missing registration — is what stops B from being dialled.
#[tokio::test(flavor = "multi_thread")]
async fn revoked_provider_is_dropped_from_discovery_and_the_survivor_serves_the_blob()
-> anyhow::Result<()> {
    let seed = b"seed".to_vec();
    let Peers {
        owner,
        root_owner,
        middle,
        root_middle,
        last,
        root_last,
        share_id,
    } = three_way(&seed).await?;

    // X is published after C joined, so C cannot hold it locally and any
    // delivery of it necessarily crossed the network.
    let payload = vec![13u8; 1024 * 1024];
    tokio::fs::write(root_owner.path().join("revoked.bin"), &payload).await?;
    wait_for_doc_entry(&owner, &share_id, "revoked.bin").await?;
    wait_for_file(&root_middle.path().join("revoked.bin"), &payload).await?;
    let hash = file_hash(&owner, &share_id, "revoked.bin").await?;

    let owner_id = owner.state.our_node_id.clone();
    let middle_id = middle.state.our_node_id.clone();
    let mut both = vec![owner_id.clone(), middle_id.clone()];
    both.sort();

    // The manifest-registration step `sync_read_mirror_once` performs for every
    // granted peer, run here on its own so the filter can be observed before
    // any download moves the blob into C's store.
    for node_id in &both {
        last.state
            .content_providers
            .register_batch(&share_id, &[hash.to_string()], node_id)
            .await;
    }

    // 1. Positive control: both holders are registered and both are trusted.
    assert_eq!(
        providers_of(&last, &share_id, &hash).await,
        both,
        "both holders must be registered before the revocation"
    );
    let mut trusted = RegistryDiscovery::new(&last.state, &share_id)
        .trusted_providers(&hash.to_string())
        .await
        .into_iter()
        .map(|id| id.to_string())
        .collect::<Vec<_>>();
    trusted.sort();
    assert_eq!(
        trusted, both,
        "C must trust both holders before the revocation"
    );

    // 2. Revoke B on C.
    // What the revocation has to stop is traffic to B from here on. The download
    // tracker is keyed by provider, not by hash, so B may already carry a success
    // from the setup: C joins through B's re-share and either holder can serve it
    // `seed.bin`. This snapshot is what makes the assertion independent of which
    // holder won that race — a contact after the revoke still moves the counters.
    let revoked_stats_before = last
        .state
        .download_stats
        .stats_for(&middle_id)
        .await
        .map(|s| (s.successes, s.failures));
    let revoke = last
        .app
        .clone()
        .oneshot(post_json(
            "/api/peers/revoke",
            serde_json::json!({ "peerId": middle_id }).to_string(),
        )?)
        .await?;
    assert_eq!(revoke.status(), StatusCode::OK);
    assert_eq!(
        json_body(revoke).await?["revoked"],
        true,
        "C must hold the grant the revocation removes"
    );

    assert_eq!(
        RegistryDiscovery::new(&last.state, &share_id)
            .trusted_providers(&hash.to_string())
            .await
            .into_iter()
            .map(|id| id.to_string())
            .collect::<Vec<_>>(),
        vec![owner_id.clone()],
        "the revoked holder must not be offered"
    );
    assert_eq!(
        providers_of(&last, &share_id, &hash).await,
        both,
        "the revoked holder stays registered, so the trust filter is what excludes it"
    );

    // 3. The fetch crosses the network and completes from the survivor.
    let (staged, was_remote) =
        kinhive_backend::sync::multi_source_download::fetch_blob_multi_source(
            &last.state,
            &share_id,
            &hash.to_string(),
        )
        .await?;
    assert!(
        was_remote,
        "X was not in C's store, so the fetch was remote"
    );
    assert_eq!(
        common::support::blob_content(staged).await,
        payload,
        "the surviving provider must serve the published bytes"
    );

    sync_once(&last, &share_id, root_last.path()).await?;
    let tree = mirror_tree(root_last.path())?;
    assert_eq!(
        tree.get("revoked.bin"),
        Some(&payload),
        "the mirror must hold X served by the surviving provider"
    );

    // B was never dialled: the fetch credits A and leaves B's counters alone.
    let served = last
        .state
        .download_stats
        .stats_for(&owner_id)
        .await
        .expect("the surviving provider must be credited");
    assert!(served.successes >= 1, "A must have served X: {served:?}");
    let revoked_stats_after = last
        .state
        .download_stats
        .stats_for(&middle_id)
        .await
        .map(|s| (s.successes, s.failures));
    assert_eq!(
        revoked_stats_after, revoked_stats_before,
        "the revoked holder must not be contacted after the revocation: \
         before={revoked_stats_before:?} after={revoked_stats_after:?}"
    );

    owner.close().await;
    middle.close().await;
    last.close().await;
    Ok(())
}
