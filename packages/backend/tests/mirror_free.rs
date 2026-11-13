//! Free a mirrored path from disk without dropping it from the selection, and
//! restore it.
//!
//! Freeing is a local disk decision on a read mirror: the file leaves the
//! mirror root, the projection row keeps its content hash and revision under
//! `PathKind::Freed`, the Space's blob store is untouched, and the reconciler
//! plans nothing for the path until an explicit restore flips it back. A
//! write-capable share is refused, because its watcher would publish a
//! tombstone for the vanished path and delete it for every member.
//!
//! Spec: specs/sync-reconciliation.md § "Freeing a Mirrored Path" (SYNC-017)

mod common;

use std::collections::BTreeMap;
use std::path::Path;
use std::str::FromStr;
use std::time::Duration;

use anyhow::Result;
use axum::body::Body;
use bytes::Bytes;
use common::support::{TestNode, json_body, post_json, wait_until};
use common::test_download_cluster::TestDownloadCluster;
use http::{Request, StatusCode};
use iroh_docs::api::protocol::{AddrInfoOptions, ShareMode};
use iroh_docs::store::Query;
use tower::ServiceExt;

use kinhive_backend::domain::trust_reducer::TrustCaps;
use kinhive_backend::handlers::join_pipeline::joined_space_policy;
use kinhive_backend::mirror_state::PathKind;
use kinhive_backend::services::share_service::sync_read_mirror_once;

fn sync_only_caps() -> TrustCaps {
    TrustCaps {
        can_discover: true,
        can_sync_from: true,
    }
}

/// A joined Space on the joiner plus the mirror root its cycles write to.
struct Joined {
    cluster: TestDownloadCluster,
    space: String,
    replica: iroh_docs::api::Doc,
    root: tempfile::TempDir,
}

impl Joined {
    /// Publish `files` on a fresh Space owned by node 1 and join it on node 0.
    async fn start(files: &[(&str, &[u8])]) -> Result<Self> {
        let cluster = TestDownloadCluster::start(2).await?;
        let owner = cluster.node(1);
        let joiner = cluster.node(0);

        let doc = owner.state.docs.create().await?;
        let space = doc.id().to_string();
        let author = owner.state.docs.author_default().await?;
        cluster.grant_trust(1, 0, &space, sync_only_caps()).await?;

        for (path, content) in files {
            let payload = Bytes::copy_from_slice(content);
            cluster
                .ingest_blob_for(1, 0, &space, payload.clone())
                .await?;
            doc.set_bytes(
                author,
                format!("meta:file:{path}"),
                Bytes::from(format!("{{\"size\":{}}}", content.len())),
            )
            .await?;
            doc.set_bytes(author, format!("file:{path}"), payload)
                .await?;
        }

        let ticket = doc
            .share(ShareMode::Read, AddrInfoOptions::RelayAndAddresses)
            .await?;
        let replica = joiner
            .state
            .docs
            .import_namespace(ticket.capability)
            .await?;
        replica.set_download_policy(joined_space_policy()).await?;
        replica.start_sync(ticket.nodes).await?;

        let keys: Vec<String> = files
            .iter()
            .flat_map(|(path, _)| [format!("file:{path}"), format!("meta:file:{path}")])
            .collect();
        wait_until(Duration::from_secs(30), Duration::from_millis(50), || {
            let keys = keys.clone();
            let replica = replica.clone();
            async move {
                for key in &keys {
                    if replica
                        .get_one(Query::single_latest_per_key().key_exact(key))
                        .await?
                        .is_none()
                    {
                        return Ok(false);
                    }
                }
                Ok(true)
            }
        })
        .await?;

        let root = tempfile::tempdir()?;
        // The join pipeline persists the mirror root when it starts the read
        // sync; the harness stands that up directly so the path endpoints can
        // resolve it.
        joiner
            .state
            .mirror_state
            .upsert_read_mirror_root(&space, &root.path().to_string_lossy())
            .await?;

        Ok(Self {
            cluster,
            space,
            replica,
            root,
        })
    }

    fn joiner(&self) -> &common::test_download_cluster::ClusterNode {
        self.cluster.node(0)
    }

    fn root(&self) -> &Path {
        self.root.path()
    }

    /// Run one read-mirror cycle, which materializes every selected path.
    async fn cycle(&self) -> Result<()> {
        sync_read_mirror_once(
            &self.joiner().state,
            kinhive_backend::space_id_from_namespace(self.replica.id()),
            self.root().to_path_buf(),
        )
        .await
    }

    /// Mirror root contents: relative path -> bytes.
    fn tree(&self) -> Result<BTreeMap<String, Vec<u8>>> {
        let mut tree = BTreeMap::new();
        for entry in walkdir::WalkDir::new(self.root()).follow_links(false) {
            let entry = entry?;
            if !entry.file_type().is_file() {
                continue;
            }
            let relative = entry
                .path()
                .strip_prefix(self.root())?
                .to_string_lossy()
                .replace('\\', "/");
            tree.insert(relative, std::fs::read(entry.path())?);
        }
        Ok(tree)
    }

    async fn entry(
        &self,
        path: &str,
    ) -> Result<Option<kinhive_backend::mirror_state::MirrorEntry>> {
        self.joiner()
            .state
            .mirror_state
            .get_entry(&self.space, path)
            .await
    }

    /// Whether the joiner's blob store holds `path`'s published content.
    async fn holds_blob(&self, path: &str) -> Result<bool> {
        let hash = self
            .replica
            .get_one(Query::single_latest_per_key().key_exact(format!("file:{path}")))
            .await?
            .ok_or_else(|| anyhow::anyhow!("no file entry for {path}"))?
            .content_hash();
        Ok(self.joiner().state.blobs.get_bytes(hash).await.is_ok())
    }

    /// POST one of the path endpoints through the joiner's router.
    async fn post_path(&self, route: &str, path: &str) -> Result<(StatusCode, serde_json::Value)> {
        let body = serde_json::json!({ "shareId": self.space, "relativePath": path }).to_string();
        let resp = kinhive_backend::build_router(self.joiner().state.clone())
            .oneshot(post_json(route, body)?)
            .await?;
        let status = resp.status();
        Ok((status, json_body(resp).await?))
    }

    async fn free(&self, path: &str) -> Result<(StatusCode, serde_json::Value)> {
        self.post_path("/api/shareFreePath", path).await
    }

    async fn restore(&self, path: &str) -> Result<(StatusCode, serde_json::Value)> {
        self.post_path("/api/shareRestorePath", path).await
    }
}

/// Freeing a mirrored path removes the file from the mirror root and leaves the
/// Space's blob store untouched: the content hash stays referenced, so the
/// reclaim live set still counts it.
///
/// Spec: specs/sync-reconciliation.md § "Freeing a Mirrored Path" (SYNC-017)
#[tokio::test(flavor = "multi_thread")]
async fn freeing_a_path_leaves_the_blob_in_the_store() -> Result<()> {
    let joined = Joined::start(&[("keep.txt", b"keep me"), ("big.bin", b"0123456789")]).await?;
    joined.cycle().await?;
    assert!(
        joined.tree()?.contains_key("big.bin"),
        "precondition: mirrored"
    );

    let (status, body) = joined.free("big.bin").await?;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["freedBytes"], 10, "{body}");
    assert_eq!(body["blobRetained"], true, "{body}");
    assert_eq!(body["pathKind"], "freed", "{body}");

    let tree = joined.tree()?;
    assert!(
        !tree.contains_key("big.bin"),
        "the file left the mirror root"
    );
    assert!(
        tree.contains_key("keep.txt"),
        "freeing one path must not touch another"
    );

    assert!(
        joined.holds_blob("big.bin").await?,
        "the Space's blob store must keep the content"
    );
    let published = joined
        .replica
        .get_one(Query::single_latest_per_key().key_exact("file:big.bin"))
        .await?
        .expect("the document still publishes the path")
        .content_hash()
        .to_string();
    assert!(
        joined
            .joiner()
            .state
            .mirror_state
            .list_referenced_hashes(&joined.space)
            .await?
            .contains(&published),
        "the freed row still references its content hash, so the reclaim live set keeps the blob"
    );

    Ok(())
}

/// A freed path is not re-planned: the next cycle emits no `Create` for it, and
/// the row stays `Freed` instead of flipping to `Available`.
///
/// Spec: specs/sync-reconciliation.md § "Freeing a Mirrored Path" (SYNC-017)
#[tokio::test(flavor = "multi_thread")]
async fn a_freed_path_is_not_replanned() -> Result<()> {
    let joined = Joined::start(&[("big.bin", b"0123456789")]).await?;
    joined.cycle().await?;
    let (status, body) = joined.free("big.bin").await?;
    assert_eq!(status, StatusCode::OK, "{body}");

    joined.cycle().await?;

    assert!(
        !joined.tree()?.contains_key("big.bin"),
        "a later cycle must not materialize a freed path"
    );
    let entry = joined.entry("big.bin").await?.expect("the row stays");
    assert_eq!(
        entry.path_kind,
        PathKind::Freed,
        "a freed row must not be reclassified as available"
    );
    assert!(entry.content_hash.is_some(), "the hash stays visible");
    assert!(
        entry.last_seen_revision.is_some(),
        "the revision stays visible"
    );

    Ok(())
}

/// Restoring a freed path materializes it again with no network fetch while the
/// blob is still local, and flips the row back to `Mirrored`.
///
/// Spec: specs/sync-reconciliation.md § "Freeing a Mirrored Path" (SYNC-017)
#[tokio::test(flavor = "multi_thread")]
async fn restoring_a_freed_path_fetches_nothing() -> Result<()> {
    let joined = Joined::start(&[("big.bin", b"0123456789")]).await?;
    joined.cycle().await?;
    let (status, body) = joined.free("big.bin").await?;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        joined.entry("big.bin").await?.unwrap().path_kind,
        PathKind::Freed
    );

    let (status, body) = joined.restore("big.bin").await?;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["restoredBytes"], 10, "{body}");
    assert_eq!(
        body["fetchedFromNetwork"], false,
        "a local blob must be served from the store: {body}"
    );
    assert_eq!(body["pathKind"], "mirrored", "{body}");

    assert_eq!(
        joined.tree()?.get("big.bin").map(Vec::as_slice),
        Some(b"0123456789".as_slice()),
        "the restored file carries the published content"
    );
    assert_eq!(
        joined.entry("big.bin").await?.unwrap().path_kind,
        PathKind::Mirrored
    );

    Ok(())
}

/// Freeing a path that is not mirrored, or whose file is already gone, succeeds
/// idempotently and records no conflict.
///
/// Spec: specs/sync-reconciliation.md § "Freeing a Mirrored Path" (SYNC-017)
#[tokio::test(flavor = "multi_thread")]
async fn freeing_a_missing_path_is_idempotent() -> Result<()> {
    let joined = Joined::start(&[("big.bin", b"0123456789")]).await?;
    joined.cycle().await?;

    // The file is deleted behind the endpoint's back: the row still says
    // mirrored, so the call has to answer zero bytes rather than fail.
    std::fs::remove_file(joined.root().join("big.bin"))?;
    let (status, body) = joined.free("big.bin").await?;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["freedBytes"], 0, "{body}");

    // A second call on the now-freed path is a no-op too.
    let (status, body) = joined.free("big.bin").await?;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["freedBytes"], 0, "{body}");

    // A path this node holds no row for at all: nothing to free, no conflict.
    let (status, body) = joined.free("never-seen.txt").await?;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["freedBytes"], 0, "{body}");

    let conflicts = joined
        .joiner()
        .state
        .mirror_state
        .list_active_conflicts(&joined.space)
        .await?;
    assert!(
        conflicts.is_empty(),
        "freeing must never record a conflict: {conflicts:?}"
    );

    Ok(())
}

/// Freeing a path on a write-capable share is refused with one error naming
/// why, and the file stays on disk.
///
/// Spec: specs/sync-reconciliation.md § "Freeing a Mirrored Path" (SYNC-017)
#[tokio::test(flavor = "multi_thread")]
async fn freeing_a_path_on_a_write_share_is_refused() -> Result<()> {
    let node = TestNode::start().await?;
    let source = tempfile::tempdir()?;
    std::fs::write(source.path().join("owned.txt"), b"owned content")?;

    let resp = node
        .app
        .clone()
        .oneshot(post_json(
            "/api/shareCreate",
            serde_json::json!({
                "name": "Write Share",
                "rootPath": source.path().to_string_lossy(),
            })
            .to_string(),
        )?)
        .await?;
    assert_eq!(resp.status(), StatusCode::OK);
    let share = json_body(resp).await?;
    let share_id = share["id"].as_str().unwrap().to_string();

    // The watcher is what makes the share write-capable: the create path starts
    // it, so the refusal has to see it running.
    wait_until(Duration::from_secs(15), Duration::from_millis(50), || {
        let state = node.state.clone();
        let space_id = kinhive_backend::domain::space::SpaceId::from_str(&share_id).unwrap();
        async move { Ok(state.watchers.has_watcher(&space_id).await) }
    })
    .await?;

    let resp = node
        .app
        .clone()
        .oneshot(post_json(
            "/api/shareFreePath",
            serde_json::json!({ "shareId": share_id, "relativePath": "owned.txt" }).to_string(),
        )?)
        .await?;
    assert_eq!(
        resp.status(),
        StatusCode::CONFLICT,
        "a write-capable share must be refused"
    );
    let body = json_body(resp).await?;
    let message = body["error"].as_str().unwrap_or_default();
    assert!(
        message.contains("write-capable"),
        "the error names the reason: {message}"
    );
    assert!(
        message.contains("tombstone"),
        "the error names the consequence: {message}"
    );

    assert!(
        source.path().join("owned.txt").exists(),
        "a refused free must leave the file on disk"
    );

    node.close().await;
    Ok(())
}

/// Freeing one of two paths that share a content hash leaves the other one
/// alone: the row is per path, and so is the file.
///
/// Spec: specs/sync-reconciliation.md § "Freeing a Mirrored Path" (SYNC-017)
#[tokio::test(flavor = "multi_thread")]
async fn freeing_a_path_does_not_touch_a_sibling_with_the_same_hash() -> Result<()> {
    let joined = Joined::start(&[("a.txt", b"same content"), ("b.txt", b"same content")]).await?;
    joined.cycle().await?;
    assert_eq!(joined.tree()?.len(), 2, "precondition: both mirrored");

    let (status, body) = joined.free("a.txt").await?;
    assert_eq!(status, StatusCode::OK, "{body}");

    let tree = joined.tree()?;
    assert!(!tree.contains_key("a.txt"), "the freed path left the disk");
    assert_eq!(
        tree.get("b.txt").map(Vec::as_slice),
        Some(b"same content".as_slice()),
        "a sibling sharing the content hash keeps its file"
    );
    assert_eq!(
        joined.entry("b.txt").await?.unwrap().path_kind,
        PathKind::Mirrored
    );

    Ok(())
}

/// A freed path stays in the selection: the selection endpoint counts it as a
/// manifest path, and the freed listing reports its hash and revision.
///
/// Spec: specs/sync-reconciliation.md § "Freeing a Mirrored Path" (SYNC-017)
#[tokio::test(flavor = "multi_thread")]
async fn a_freed_path_stays_in_the_selection() -> Result<()> {
    let joined = Joined::start(&[("big.bin", b"0123456789"), ("keep.txt", b"keep")]).await?;
    joined.cycle().await?;
    let (status, body) = joined.free("big.bin").await?;
    assert_eq!(status, StatusCode::OK, "{body}");

    let resp = kinhive_backend::build_router(joined.joiner().state.clone())
        .oneshot(
            Request::builder()
                .uri(format!("/api/shares/{}/selection", joined.space))
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(resp.status(), StatusCode::OK);
    let body = json_body(resp).await?;
    assert_eq!(
        body["selectedPaths"], 2,
        "a freed path is still selected, so the count includes it: {body}"
    );

    let resp = kinhive_backend::build_router(joined.joiner().state.clone())
        .oneshot(
            Request::builder()
                .uri(format!("/api/shares/{}/freed", joined.space))
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(resp.status(), StatusCode::OK);
    let freed = json_body(resp).await?;
    let rows = freed.as_array().expect("a list");
    assert_eq!(rows.len(), 1, "{freed}");
    assert_eq!(rows[0]["relativePath"], "big.bin");
    assert!(rows[0]["contentHash"].is_string(), "{freed}");
    assert!(rows[0]["lastSeenRevision"].is_string(), "{freed}");

    Ok(())
}

/// The response words the retained blob as a per-node consequence of serving
/// being off by default, never as a protocol guarantee.
///
/// Spec: specs/sync-reconciliation.md § "Freeing a Mirrored Path" (SYNC-017)
#[tokio::test(flavor = "multi_thread")]
async fn the_free_response_does_not_promise_a_protocol_guarantee() -> Result<()> {
    let joined = Joined::start(&[("big.bin", b"0123456789")]).await?;
    joined.cycle().await?;
    let (status, body) = joined.free("big.bin").await?;
    assert_eq!(status, StatusCode::OK, "{body}");

    let note = body["note"].as_str().unwrap_or_default();
    assert!(note.contains("Freed 10 B from disk"), "{note}");
    assert!(note.contains("this node's store"), "{note}");
    assert!(
        note.contains("serves no content unless it activates serving"),
        "the note ties retention to serving being off by default: {note}"
    );

    Ok(())
}
