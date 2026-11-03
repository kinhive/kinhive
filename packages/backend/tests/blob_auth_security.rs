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
};
use kinhive_backend::domain::event_emitter::{emit_strict, peer_event};
use kinhive_backend::domain::peer_reducer::PeerEvent;
use kinhive_backend::domain::trust_reducer::TrustCaps;
use kinhive_backend::sync::multi_source_download::get_bytes_multi_source;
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

// ── On-the-wire enforcement (real iroh-blobs transfers) ─────────────────────

fn sync_only_caps() -> TrustCaps {
    TrustCaps {
        can_discover: true,
        can_sync_from: true,
        can_announce_to: false,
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
        get_bytes_multi_source(&cluster.nodes[0].state, SPACE, &untracked.to_string()).await;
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
    let result = get_bytes_multi_source(&cluster.nodes[2].state, SPACE, &tracked.to_string()).await;
    assert!(
        result.is_err(),
        "a tracked hash must be denied for a peer without a share grant"
    );

    let (bytes, was_remote) =
        get_bytes_multi_source(&cluster.nodes[0].state, SPACE, &tracked.to_string()).await?;
    assert_eq!(bytes.as_ref(), b"payload tracked");
    assert!(
        was_remote,
        "control fetch for the granted peer must succeed"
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
