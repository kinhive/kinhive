//! Blob-level authorization must fail closed (SEC-005).
//!
//! A peer that completed the QUIC handshake may only fetch a blob when a
//! projected grant covers a share that references its hash. Untracked hashes
//! are denied unless explicitly allow-listed, and store errors deny instead of
//! allow. The share index is rebuilt from the persisted doc manifests at
//! startup so the deny-by-default policy never blocks legitimate fetches.

mod common;

use std::sync::Arc;

use anyhow::Result;
use bytes::Bytes;
use common::share_ticket_flow::create_share;
use common::support::{TestNode, wait_until};
use common::test_download_cluster::TestDownloadCluster;
use iroh_blobs::Hash;
use iroh_docs::store::Query;

use kinhive_backend::blob_auth::{
    BlobAccessDecision, BlobShareIndex, InternalBlobAllowList, ShareId, authorize_blob_access,
    authorize_blob_access_v2, authorize_blob_batch,
};
use kinhive_backend::domain::peer_reducer::PeerEvent;
use kinhive_backend::domain::trust_reducer::TrustCaps;
use kinhive_backend::event_emitter::{emit_strict, peer_event};
use kinhive_backend::sync::multi_source_download::fetch_blob_multi_source;
use kinhive_backend::ticket_store::SqliteTicketStore;

const SHARE: &str = "1111111111111111111111111111111111111111111111111111111111111111";
const OTHER_SHARE: &str = "2222222222222222222222222222222222222222222222222222222222222222";
const PEER: &str = "peer-under-test";
const SPACE: &str = "space-blob-auth";

async fn open_store(dir: &std::path::Path) -> Arc<SqliteTicketStore> {
    Arc::new(
        SqliteTicketStore::load(dir.join("tickets.sqlite3"))
            .await
            .expect("open ticket store"),
    )
}

async fn grant_share(store: &SqliteTicketStore, node_id: &str, share_id: &str) {
    emit_strict(
        store,
        &[peer_event(
            node_id,
            PeerEvent::GrantCreated {
                node_id: node_id.to_string(),
                share_id: share_id.to_string(),
                capability: "Read".to_string(),
                entitlement_id: None,
                grant_id: kinhive_backend::services::window_service::new_grant_id(),
                epoch: 0,
            },
        )],
    )
    .await
    .expect("emit grant");
}

/// Spec: specs/authorization.md § "Blob-Level Authorization" [AUTH-006, AUTH-008]
#[tokio::test]
async fn untracked_hash_is_denied_by_default() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let store = open_store(dir.path()).await;
    let index = BlobShareIndex::new();
    let internal = InternalBlobAllowList::new();

    let decision =
        authorize_blob_access(&store, PEER, &Hash::from([1u8; 32]), &index, &internal).await;
    assert_eq!(decision, BlobAccessDecision::DenyUnknownHash);
    Ok(())
}

/// Spec: specs/authorization.md § "Blob-Level Authorization" [AUTH-008]
#[tokio::test]
async fn internal_allow_list_bypasses_share_grants() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let store = open_store(dir.path()).await;
    let index = BlobShareIndex::new();
    let internal = InternalBlobAllowList::new();
    let hash = Hash::from([2u8; 32]);

    assert_eq!(
        authorize_blob_access(&store, PEER, &hash, &index, &internal).await,
        BlobAccessDecision::DenyUnknownHash
    );
    internal.allow(hash);
    assert_eq!(
        authorize_blob_access(&store, PEER, &hash, &index, &internal).await,
        BlobAccessDecision::Allow
    );
    Ok(())
}

/// Spec: specs/authorization.md § "Blob-Level Authorization" [AUTH-007]
#[tokio::test]
async fn tracked_hash_without_grant_is_denied() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let store = open_store(dir.path()).await;
    let index = BlobShareIndex::new();
    let internal = InternalBlobAllowList::new();
    let hash = Hash::from([3u8; 32]);
    index.register(hash, SHARE).await;

    assert_eq!(
        authorize_blob_access(&store, PEER, &hash, &index, &internal).await,
        BlobAccessDecision::DenyNoGrant
    );
    Ok(())
}

/// Spec: specs/authorization.md § "Blob-Level Authorization" [AUTH-007]
#[tokio::test]
async fn grant_for_referencing_share_allows_fetch() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let store = open_store(dir.path()).await;
    let index = BlobShareIndex::new();
    let internal = InternalBlobAllowList::new();
    let hash = Hash::from([4u8; 32]);
    index.register(hash, SHARE).await;
    grant_share(&store, PEER, SHARE).await;

    assert_eq!(
        authorize_blob_access(&store, PEER, &hash, &index, &internal).await,
        BlobAccessDecision::Allow
    );
    Ok(())
}

/// Spec: specs/authorization.md § "Blob-Level Authorization" [AUTH-007]
#[tokio::test]
async fn grant_for_another_share_does_not_allow_fetch() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let store = open_store(dir.path()).await;
    let index = BlobShareIndex::new();
    let internal = InternalBlobAllowList::new();
    let hash = Hash::from([5u8; 32]);
    index.register(hash, SHARE).await;
    grant_share(&store, PEER, OTHER_SHARE).await;

    assert_eq!(
        authorize_blob_access(&store, PEER, &hash, &index, &internal).await,
        BlobAccessDecision::DenyNoGrant
    );
    Ok(())
}

/// Spec: specs/authorization.md § "Blob-Level Authorization" [AUTH-009]
#[tokio::test]
async fn store_error_fails_closed() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let store = open_store(dir.path()).await;
    let index = BlobShareIndex::new();
    let internal = InternalBlobAllowList::new();
    let hash = Hash::from([6u8; 32]);
    index.register(hash, SHARE).await;
    grant_share(&store, PEER, SHARE).await;

    // Break the event log underneath the store: grant lookups can no longer
    // prove authorization, so the request must be denied.
    let conn = rusqlite::Connection::open(dir.path().join("tickets.sqlite3"))?;
    conn.execute("DROP TABLE events", [])?;

    assert_eq!(
        authorize_blob_access(&store, PEER, &hash, &index, &internal).await,
        BlobAccessDecision::DenyStoreError
    );
    Ok(())
}

/// Spec: specs/authorization.md § "Blob-Level Authorization" [AUTH-021]
#[tokio::test]
async fn deny_paths_do_equal_work() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let store = open_store(dir.path()).await;
    let index = BlobShareIndex::new();
    let internal = InternalBlobAllowList::new();
    let unknown = Hash::from([7u8; 32]);
    let tracked = Hash::from([8u8; 32]);
    index.register(tracked, OTHER_SHARE).await;

    let before = store.grant_projections();
    assert_eq!(
        authorize_blob_access_v2(&store, PEER, &unknown, &index, &internal, None).await,
        BlobAccessDecision::DenyUnknownHash
    );
    let unknown_work = store.grant_projections() - before;

    let before = store.grant_projections();
    assert_eq!(
        authorize_blob_access_v2(&store, PEER, &tracked, &index, &internal, None).await,
        BlobAccessDecision::DenyNoGrant
    );
    let no_grant_work = store.grant_projections() - before;

    assert_eq!(
        unknown_work, no_grant_work,
        "an untracked hash and a tracked hash without a grant must cost the same store lookups"
    );
    assert_eq!(unknown_work, 1, "one refusal is one grant projection");

    // The allowed path keeps the same single projection.
    let allowed = Hash::from([9u8; 32]);
    index.register(allowed, SHARE).await;
    grant_share(&store, PEER, SHARE).await;
    let before = store.grant_projections();
    assert_eq!(
        authorize_blob_access_v2(&store, PEER, &allowed, &index, &internal, None).await,
        BlobAccessDecision::Allow
    );
    assert_eq!(
        store.grant_projections() - before,
        1,
        "the allowed path must not pay more than a refusal"
    );

    // Wall clock: the samples interleave, so a loaded box slows both refusals
    // alike. Equal work keeps the totals inside a 2x band (measured ~1.0); a
    // path that skipped the projection runs orders of magnitude faster.
    const SAMPLES: u32 = 128;
    const TOLERANCE: f64 = 2.0;
    let (mut unknown_ns, mut no_grant_ns) = (0u128, 0u128);
    for _ in 0..SAMPLES {
        let started = std::time::Instant::now();
        authorize_blob_access_v2(&store, PEER, &unknown, &index, &internal, None).await;
        unknown_ns += started.elapsed().as_nanos();

        let started = std::time::Instant::now();
        authorize_blob_access_v2(&store, PEER, &tracked, &index, &internal, None).await;
        no_grant_ns += started.elapsed().as_nanos();
    }
    let (faster, slower) = if unknown_ns <= no_grant_ns {
        (unknown_ns, no_grant_ns)
    } else {
        (no_grant_ns, unknown_ns)
    };
    assert!(faster > 0, "the refusals must take measurable time");
    assert!(
        slower as f64 <= faster as f64 * TOLERANCE,
        "refusals differ by more than the {TOLERANCE}x tolerance over {SAMPLES} samples: \
         untracked {unknown_ns}ns vs ungranted {no_grant_ns}ns"
    );
    Ok(())
}

/// Spec: specs/authorization.md § "Blob-Level Authorization" [AUTH-021]
#[tokio::test]
async fn get_many_examines_every_hash_before_denying() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let store = open_store(dir.path()).await;
    let index = BlobShareIndex::new();
    let internal = InternalBlobAllowList::new();
    let allowed = Hash::from([11u8; 32]);
    let ungranted = Hash::from([12u8; 32]);
    let unknown = Hash::from([13u8; 32]);
    index.register(allowed, SHARE).await;
    index.register(ungranted, OTHER_SHARE).await;
    grant_share(&store, PEER, SHARE).await;

    let denied_first = [unknown, allowed, ungranted];
    let denied_last = [allowed, ungranted, unknown];
    for batch in [denied_first.as_slice(), denied_last.as_slice()] {
        let grants_before = store.grant_projections();
        let lookups_before = index.share_lookups();
        assert!(
            !authorize_blob_batch(&store, PEER, batch, &index, &internal).await,
            "a batch that contains a refused hash is refused"
        );
        assert_eq!(
            store.grant_projections() - grants_before,
            1,
            "a non-empty batch queries peer grants once"
        );
        assert_eq!(
            index.share_lookups() - lookups_before,
            batch.len() as u64,
            "every hash is examined, whatever position the refusal sits in"
        );
    }

    let grants_before = store.grant_projections();
    let lookups_before = index.share_lookups();
    assert!(authorize_blob_batch(&store, PEER, &[allowed, allowed], &index, &internal).await);
    assert_eq!(store.grant_projections() - grants_before, 1);
    assert_eq!(index.share_lookups() - lookups_before, 2);

    let grants_before = store.grant_projections();
    let lookups_before = index.share_lookups();
    assert!(authorize_blob_batch(&store, PEER, &[], &index, &internal).await);
    assert_eq!(store.grant_projections() - grants_before, 0);
    assert_eq!(index.share_lookups() - lookups_before, 0);
    Ok(())
}

// ── On-the-wire enforcement (real iroh-blobs transfers) ─────────────────────

fn sync_only_caps() -> TrustCaps {
    TrustCaps {
        can_discover: true,
        can_sync_from: true,
    }
}

/// Spec: specs/authorization.md § "Blob-Level Authorization" [AUTH-008]
#[tokio::test(flavor = "multi_thread")]
async fn blob_fetches_are_deny_by_default_on_the_wire() -> Result<()> {
    let cluster = TestDownloadCluster::start(3).await?;
    // 0 = consumer with a grant, 1 = provider, 2 = trusted peer without one.
    cluster.grant_trust(1, 0, SPACE, sync_only_caps()).await?;
    cluster.grant_trust(1, 2, SPACE, sync_only_caps()).await?;

    let tracked = cluster
        .ingest_blob_for(1, 0, SPACE, Bytes::from_static(b"payload tracked"))
        .await?;
    let untracked = cluster
        .ingest_blob_for(1, 0, SPACE, Bytes::from_static(b"payload untracked"))
        .await?;
    cluster
        .node(1)
        .state
        .blob_share_index
        .replace_share(SPACE, &[tracked])
        .await;

    let result =
        fetch_blob_multi_source(&cluster.nodes[0].state, SPACE, &untracked.to_string()).await;
    assert!(
        result.is_err(),
        "a hash no share references must be denied even for a granted peer"
    );

    let provider_id = cluster.node(1).node_id();
    cluster.nodes[2]
        .state
        .content_providers
        .register(SPACE, &tracked.to_string(), &provider_id)
        .await;
    let result =
        fetch_blob_multi_source(&cluster.nodes[2].state, SPACE, &tracked.to_string()).await;
    assert!(
        result.is_err(),
        "a tracked hash must be denied for a peer without a share grant"
    );

    let (staged, was_remote) =
        fetch_blob_multi_source(&cluster.nodes[0].state, SPACE, &tracked.to_string()).await?;
    assert_eq!(
        common::support::blob_content(staged).await,
        b"payload tracked"
    );
    assert!(
        was_remote,
        "control fetch for the granted peer must succeed"
    );

    cluster.close().await;
    Ok(())
}

// ── Collection children (AUTH-020) ──────────────────────────────────────────

/// Spec: specs/authorization.md § "Blob-Level Authorization" [AUTH-020]
#[tokio::test(flavor = "multi_thread")]
async fn get_with_child_offsets_is_denied() -> Result<()> {
    use iroh_blobs::get::fsm;
    use iroh_blobs::hashseq::HashSeq;
    use iroh_blobs::protocol::{ChunkRanges, ChunkRangesSeq, ERR_PERMISSION, GetRequest};

    // 0 = provider holding the collection, 1 = peer with a grant for its space.
    let cluster = TestDownloadCluster::start(2).await?;
    cluster.grant_trust(0, 1, SPACE, sync_only_caps()).await?;

    let child_hash = cluster.nodes[0]
        .state
        .blobs
        .add_bytes(Bytes::from_static(b"collection child payload"))
        .temp_tag()
        .await?
        .hash();
    cluster.nodes[0]
        .state
        .blobs
        .tags()
        .set(child_hash.to_string(), child_hash)
        .await?;

    let hash_seq: HashSeq = [child_hash].into_iter().collect();
    let root_bytes: Bytes = hash_seq.into();
    let root = cluster
        .ingest_blob_for(0, 1, SPACE, root_bytes.clone())
        .await?;
    // The child is tracked for the same space, so the denial below comes from
    // the request's shape, not from the child's hash being unknown.
    cluster.nodes[0]
        .state
        .blob_share_index
        .register(child_hash, SPACE)
        .await;

    let (staged, was_remote) =
        fetch_blob_multi_source(&cluster.nodes[1].state, SPACE, &root.to_string()).await?;
    assert_eq!(
        common::support::blob_content(staged).await,
        root_bytes,
        "the whole-blob fetch must still succeed"
    );
    assert!(was_remote, "the root must be fetched from the provider");

    let connection = cluster.nodes[1]
        .state
        .endpoint
        .connect(cluster.nodes[0].endpoint_addr(), iroh_blobs::ALPN)
        .await?;
    let child_request = GetRequest::new(
        root,
        ChunkRangesSeq::from_ranges([ChunkRanges::empty(), ChunkRanges::all()]),
    );
    let connected = fsm::start(connection, child_request, Default::default())
        .next()
        .await?;
    let fsm::ConnectedNext::StartChild(child) = connected.next().await? else {
        anyhow::bail!("a child-offset request must start at a child");
    };
    let denial = tokio::time::timeout(
        std::time::Duration::from_secs(30),
        child.next(child_hash).next(),
    )
    .await
    .expect("a child request must not hang")
    .expect_err("a child-offset request must be denied");
    let denial: iroh_blobs::get::GetError = denial.into();
    assert_eq!(
        denial.iroh_error_code(),
        Some(ERR_PERMISSION),
        "expected a permission abort, got: {denial:?}"
    );

    cluster.close().await;
    Ok(())
}

// ── Push and observe (AUTH-008, AUTH-018) ──────────────────────────────────

/// A peer cannot seed a provider's store: `push` is refused for every peer.
///
/// Mutation check: `push: RequestMode::None` in the mask of
/// `create_blob_auth_sender` processes the request without an event instead of
/// rejecting it, so the pushed blob lands in the provider's store and the
/// second status assertion fails.
///
/// Spec: specs/authorization.md § "Blob-Level Authorization" [AUTH-008, AUTH-018]
#[tokio::test(flavor = "multi_thread")]
async fn push_from_an_ungranted_peer_is_refused_on_the_wire() -> Result<()> {
    use iroh_blobs::api::proto::BlobStatus;
    use iroh_blobs::protocol::{ChunkRangesSeq, PushRequest};

    // 0 = consumer with a grant, 1 = provider, 2 = trusted peer without one.
    let cluster = TestDownloadCluster::start(3).await?;
    cluster.grant_trust(1, 0, SPACE, sync_only_caps()).await?;
    cluster.grant_trust(1, 2, SPACE, sync_only_caps()).await?;
    let tracked = cluster
        .ingest_blob_for(1, 0, SPACE, Bytes::from_static(b"payload tracked"))
        .await?;

    // The pushing node holds the payload locally; the provider does not.
    let pushed = cluster
        .ingest_blob(2, Bytes::from_static(b"payload pushed"))
        .await?;
    assert_eq!(
        cluster.nodes[1].state.blobs.status(pushed).await?,
        BlobStatus::NotFound,
        "the provider must not hold the pushed blob before the attempt"
    );

    let connection = cluster.nodes[2]
        .state
        .endpoint
        .connect(cluster.nodes[1].endpoint_addr(), iroh_blobs::ALPN)
        .await?;
    // Keep the connection alive past the transfer: the handle is the last one,
    // so dropping it before the provider has read the bytes aborts the import
    // and a wrongly accepted push would go unnoticed.
    let push = cluster.nodes[2].state.blobs.remote().execute_push(
        connection.clone(),
        PushRequest::new(pushed, ChunkRangesSeq::root()),
    );
    // A refused push may surface as a client-side error or not at all, so the
    // verdict is the provider's store. A wrongly accepted push leaves a full or
    // partial blob within the transfer's own duration, so poll for that state
    // over a bounded window before concluding that no byte was accepted.
    let _ = tokio::time::timeout(std::time::Duration::from_secs(30), push.complete()).await;
    for _ in 0..20 {
        let status = cluster.nodes[1].state.blobs.status(pushed).await?;
        if matches!(
            status,
            BlobStatus::Complete { .. } | BlobStatus::Partial { .. }
        ) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }

    assert_eq!(
        cluster.nodes[1].state.blobs.status(pushed).await?,
        BlobStatus::NotFound,
        "a pushed blob must not be accepted by the provider"
    );
    assert!(
        matches!(
            cluster.nodes[1].state.blobs.status(tracked).await?,
            BlobStatus::Complete { .. }
        ),
        "control: the provider still holds the blob it serves"
    );

    cluster.close().await;
    Ok(())
}

/// `observe` carries the same grant policy as `get`: the bitfield is served to
/// a granted peer and refused to a peer without a grant, revealing nothing.
///
/// Mutation check: `observe: ObserveMode::None` in the mask processes the
/// request without an event, so the ungranted peer is served and the refusal
/// arm below fails.
///
/// Spec: specs/authorization.md § "Blob-Level Authorization" [AUTH-018]
#[tokio::test(flavor = "multi_thread")]
async fn observe_follows_the_share_grant_on_the_wire() -> Result<()> {
    use futures_util::StreamExt;
    use iroh_blobs::protocol::ObserveRequest;

    // 0 = consumer with a grant, 1 = provider, 2 = trusted peer without one.
    let cluster = TestDownloadCluster::start(3).await?;
    cluster.grant_trust(1, 0, SPACE, sync_only_caps()).await?;
    cluster.grant_trust(1, 2, SPACE, sync_only_caps()).await?;
    let tracked = cluster
        .ingest_blob_for(1, 0, SPACE, Bytes::from_static(b"payload observed"))
        .await?;

    let connection = cluster.nodes[2]
        .state
        .endpoint
        .connect(cluster.nodes[1].endpoint_addr(), iroh_blobs::ALPN)
        .await?;
    let mut denied = Box::pin(
        cluster.nodes[2]
            .state
            .blobs
            .remote()
            .observe(connection, ObserveRequest::new(tracked)),
    );
    let verdict = tokio::time::timeout(std::time::Duration::from_secs(30), denied.next())
        .await
        .expect("an observe request must be answered")
        .expect("the observe stream must yield a verdict");
    assert!(
        verdict.is_err(),
        "an ungranted peer must not learn whether the provider holds the hash"
    );

    let connection = cluster.nodes[0]
        .state
        .endpoint
        .connect(cluster.nodes[1].endpoint_addr(), iroh_blobs::ALPN)
        .await?;
    let mut served = Box::pin(
        cluster.nodes[0]
            .state
            .blobs
            .remote()
            .observe(connection, ObserveRequest::new(tracked)),
    );
    let verdict = tokio::time::timeout(std::time::Duration::from_secs(30), served.next())
        .await
        .expect("an observe request must be answered")
        .expect("the observe stream must yield a verdict");
    assert!(
        verdict.is_ok(),
        "a granted peer must be served the bitfield"
    );

    cluster.close().await;
    Ok(())
}

// ── Startup index rebuild ───────────────────────────────────────────────────

async fn doc_entry_hash(
    state: &Arc<kinhive_backend::AppState>,
    doc_id: iroh_docs::NamespaceId,
    key: &str,
) -> Option<Hash> {
    let doc = state.docs.open(doc_id).await.ok()??;
    let entry = doc
        .get_one(Query::single_latest_per_key().key_exact(key))
        .await
        .ok()??;
    Some(entry.content_hash())
}

/// Publish one file through the real watcher and return the node, the share id
/// and the content hashes of the `file:`, `meta:file:` and `meta:name` entries.
async fn publish_probe_file() -> Result<(TestNode, String, [Hash; 3])> {
    let node = TestNode::start().await?;
    let root = tempfile::tempdir()?;
    let share = create_share(
        &node,
        "blob-index-rebuild",
        Some(root.path().to_str().unwrap()),
    )
    .await?;
    let share_id = share["id"].as_str().unwrap().to_owned();
    let doc_id: iroh_docs::NamespaceId = share_id.parse()?;
    tokio::fs::write(root.path().join("probe.txt"), b"probe-data").await?;

    wait_until(
        std::time::Duration::from_secs(30),
        std::time::Duration::from_millis(200),
        || {
            let state = &node.state;
            #[allow(clippy::redundant_locals)]
            let doc_id = doc_id;
            async move {
                Ok(doc_entry_hash(state, doc_id, "file:probe.txt")
                    .await
                    .is_some()
                    && doc_entry_hash(state, doc_id, "meta:file:probe.txt")
                        .await
                        .is_some()
                    && doc_entry_hash(state, doc_id, "meta:name").await.is_some())
            }
        },
    )
    .await?;

    let hashes = [
        doc_entry_hash(&node.state, doc_id, "file:probe.txt")
            .await
            .expect("file entry"),
        doc_entry_hash(&node.state, doc_id, "meta:file:probe.txt")
            .await
            .expect("meta entry"),
        doc_entry_hash(&node.state, doc_id, "meta:name")
            .await
            .expect("name entry"),
    ];
    Ok((node, share_id, hashes))
}

/// Spec: specs/authorization.md § "Blob-Level Authorization" [AUTH-006, AUTH-010]
#[tokio::test(flavor = "multi_thread")]
async fn rebuild_blob_share_index_registers_all_entry_kinds() -> Result<()> {
    let (node, share_id, hashes) = publish_probe_file().await?;

    let fresh = BlobShareIndex::new();
    let removed_share_ids = node.state.ticket_store.removed_share_ids().await?;
    let rebuilt = kinhive_backend::services::share_service::rebuild_blob_share_index(
        &node.state.docs,
        &fresh,
        &removed_share_ids,
    )
    .await?;
    assert!(
        rebuilt >= 3,
        "expected at least 3 indexed entries, got {rebuilt}"
    );

    let share_key = ShareId::from_share_id(&share_id);
    for hash in &hashes {
        assert!(
            fresh.shares_for_hash(hash).await.contains(&share_key),
            "rebuild must register {hash} for share {share_id}"
        );
    }
    node.close().await;
    Ok(())
}

/// Spec: specs/authorization.md § "Blob-Level Authorization" [AUTH-010]
#[tokio::test(flavor = "multi_thread")]
async fn blob_share_index_is_rebuilt_after_restart() -> Result<()> {
    let (node, share_id, hashes) = publish_probe_file().await?;
    let dir = node.close_returning_dir().await;
    let node = TestNode::start_in(dir).await?;

    let share_key = ShareId::from_share_id(&share_id);
    for hash in &hashes {
        assert!(
            node.state
                .blob_share_index
                .shares_for_hash(hash)
                .await
                .contains(&share_key),
            "startup must restore index entry for {hash}"
        );
    }
    node.close().await;
    Ok(())
}

// ── Byte-plane shadow ────────────────────────────────────────────────────────

use kinhive_backend::blob_auth::ShadowInputs;
use kinhive_backend::space_shadow::{ShadowClass, ShadowReason, ShadowState, SpaceShadow};
use kinhive_backend::store::deny_snapshot::DenySnapshot;

/// Waits until the shadow ring has folded `expected` comparisons.
async fn shadow_with(shadow: &SpaceShadow, expected: u64) -> Result<ShadowState> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        let state = shadow.snapshot().await;
        let seen = state.security_disagreements
            + state.expected_divergences
            + state.agreement
            + state.faults;
        if seen >= expected {
            return Ok(state);
        }
        anyhow::ensure!(
            std::time::Instant::now() < deadline,
            "the shadow did not fold {expected} comparisons"
        );
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
}

/// Spec: specs/authorization.md § "Space Control Plane" [AUTH-047]
#[tokio::test]
async fn shadow_never_changes_the_gate_outcome() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let store = open_store(dir.path()).await;
    let index = BlobShareIndex::new();
    let internal = InternalBlobAllowList::new();
    let hash = Hash::from([21u8; 32]);
    index.register(hash, SHARE).await;
    grant_share(&store, PEER, SHARE).await;

    let inputs = ShadowInputs {
        shadow: SpaceShadow::start().0,
        deny: Arc::new(DenySnapshot::loaded_empty()),
    };
    let before = authorize_blob_access(&store, PEER, &hash, &index, &internal).await;
    inputs.record(PEER, &hash, &index, before).await;
    let after = authorize_blob_access(&store, PEER, &hash, &index, &internal).await;
    assert_eq!(before, BlobAccessDecision::Allow);
    assert_eq!(
        before, after,
        "recording a comparison must not change the gate's answer"
    );
    let state = shadow_with(&inputs.shadow, 1).await?;
    assert_eq!(state.agreement, 1);
    assert_eq!(state.security_disagreements, 0);
    Ok(())
}

/// Spec: specs/authorization.md § "Space Control Plane" [AUTH-047]
#[tokio::test]
async fn shadow_classifies_a_denied_holder_as_a_security_disagreement() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let store = open_store(dir.path()).await;
    let index = BlobShareIndex::new();
    let internal = InternalBlobAllowList::new();
    let hash = Hash::from([22u8; 32]);
    index.register(hash, SHARE).await;
    grant_share(&store, PEER, SHARE).await;

    // The projected-grant gate still allows this peer: the grant row is live.
    let gate = authorize_blob_access(&store, PEER, &hash, &index, &internal).await;
    assert_eq!(gate, BlobAccessDecision::Allow);

    // The deny input says the peer is revoked for that Space: the target rule
    // denies, so the shadow must call this a security disagreement.
    let deny = DenySnapshot::loaded_empty();
    deny.close_grant(
        [9u8; 16],
        PEER,
        SHARE,
        kinhive_backend::services::window_service::now_secs() + 3_600,
    );
    let (shadow, handle) = SpaceShadow::start();
    let inputs = ShadowInputs {
        shadow: shadow.clone(),
        deny: Arc::new(deny),
    };
    inputs.record(PEER, &hash, &index, gate).await;
    let state = shadow_with(&shadow, 1).await?;
    assert_eq!(state.security_disagreements, 1);
    assert_eq!(state.reason_no_projection, 0);
    assert_eq!(state.input, "revocation-projection");
    handle.abort();
    Ok(())
}

/// Spec: specs/authorization.md § "Space Control Plane" [AUTH-047]
#[tokio::test]
async fn shadow_classifies_a_non_grant_holder_as_an_expected_divergence_no_projection() -> Result<()>
{
    let dir = tempfile::tempdir()?;
    let store = open_store(dir.path()).await;
    let index = BlobShareIndex::new();
    let internal = InternalBlobAllowList::new();
    let hash = Hash::from([23u8; 32]);
    index.register(hash, SHARE).await;

    let gate = authorize_blob_access(&store, PEER, &hash, &index, &internal).await;
    assert_eq!(gate, BlobAccessDecision::DenyNoGrant);
    let (shadow, handle) = SpaceShadow::start();
    let inputs = ShadowInputs {
        shadow: shadow.clone(),
        deny: Arc::new(DenySnapshot::loaded_empty()),
    };
    inputs.record(PEER, &hash, &index, gate).await;
    let state = shadow_with(&shadow, 1).await?;
    assert_eq!(state.expected_divergences, 1);
    assert_eq!(state.reason_no_projection, 1);
    assert_eq!(state.security_disagreements, 0);
    let sample = state.samples.last().expect("a sample");
    assert_eq!(sample.class, ShadowClass::ExpectedDivergence);
    assert_eq!(sample.reason, Some(ShadowReason::NoProjection));
    handle.abort();
    Ok(())
}
