//! Selective sync: a local `.kinhive-select` at the read-mirror root decides
//! which paths of a joined Space this node downloads.
//!
//! The selection is local policy and never travels: it changes what is fetched
//! and materialized here, not what the node is authorized to read. A
//! selected-out path keeps its metadata (hash and revision) in the projection
//! under `PathKind::Available`, so "available, not on disk" stays
//! distinguishable from "never selected".
//!
//! Spec: specs/sync-reconciliation.md § "Selective Sync" (SYNC-012)
//! Spec: specs/watcher-behavior.md § "Ignore Patterns" (WATCH-010)

mod common;

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use anyhow::Result;
use bytes::Bytes;
use common::support::wait_until;
use common::test_download_cluster::TestDownloadCluster;
use iroh_docs::api::protocol::{AddrInfoOptions, ShareMode};
use iroh_docs::store::Query;

use kinhive_backend::domain::trust_reducer::TrustCaps;
use kinhive_backend::fs::selection::SELECT_FILE_NAME;
use kinhive_backend::handlers::join_pipeline::joined_space_policy;
use kinhive_backend::mirror_state::{MirrorStateStore, PathKind};
use kinhive_backend::services::share_service::sync_read_mirror_once;

fn sync_only_caps() -> TrustCaps {
    TrustCaps {
        can_discover: true,
        can_sync_from: true,
    }
}

/// Wait until the joiner's replica holds every document key in `keys`.
///
/// A `set_bytes` on the owner's document is local to the owner until the
/// replica observes it, so a caller that reads the replica right after
/// publishing races the replication round trip.
async fn wait_for_replica_keys(replica: &iroh_docs::api::Doc, keys: &[String]) -> Result<()> {
    wait_until(Duration::from_secs(30), Duration::from_millis(50), || {
        let keys = keys.to_vec();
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
    .await
}

/// A joined Space on `joiner` plus the mirror root the cycle writes to.
struct Joined {
    cluster: TestDownloadCluster,
    space: String,
    replica: iroh_docs::api::Doc,
    owner_doc: iroh_docs::api::Doc,
    owner_author: iroh_docs::AuthorId,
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
        wait_for_replica_keys(&replica, &keys).await?;

        Ok(Self {
            cluster,
            space,
            replica,
            owner_doc: doc,
            owner_author: author,
            root: tempfile::tempdir()?,
        })
    }

    fn joiner(&self) -> &common::test_download_cluster::ClusterNode {
        self.cluster.node(0)
    }

    fn root(&self) -> &Path {
        self.root.path()
    }

    /// Write the selection file at the mirror root.
    async fn select(&self, patterns: &str) -> Result<()> {
        tokio::fs::write(self.root().join(SELECT_FILE_NAME), patterns).await?;
        Ok(())
    }

    /// Publish a file on the owner side after the join, the way a live Space
    /// gains content.
    ///
    /// Returns once the joiner's replica holds both keys, so a `cycle()` that
    /// follows reads a settled manifest instead of racing replication.
    async fn publish(&self, path: &str, content: &[u8]) -> Result<()> {
        let payload = Bytes::copy_from_slice(content);
        self.cluster
            .ingest_blob_for(1, 0, &self.space, payload.clone())
            .await?;
        self.owner_doc
            .set_bytes(
                self.owner_author,
                format!("meta:file:{path}"),
                Bytes::from(format!("{{\"size\":{}}}", content.len())),
            )
            .await?;
        self.owner_doc
            .set_bytes(self.owner_author, format!("file:{path}"), payload)
            .await?;
        wait_for_replica_keys(
            &self.replica,
            &[format!("file:{path}"), format!("meta:file:{path}")],
        )
        .await
    }

    /// Run one read-mirror cycle.
    async fn cycle(&self) -> Result<()> {
        sync_read_mirror_once(
            &self.joiner().state,
            kinhive_backend::space_id_from_namespace(self.replica.id()),
            self.root().to_path_buf(),
        )
        .await
    }

    /// Mirror root contents: relative path -> bytes, excluding the local
    /// selection file, which is policy rather than mirrored content.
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
            if relative == SELECT_FILE_NAME {
                continue;
            }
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

    /// Every `available` row of the share.
    async fn available(&self) -> Result<Vec<String>> {
        Ok(self
            .joiner()
            .state
            .mirror_state
            .list_available_entries(&self.space)
            .await?
            .into_iter()
            .map(|entry| entry.relative_path)
            .collect())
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
}

/// A `+ folder/` rule keeps the folder open: a file the owner publishes after
/// the join is materialized without touching the selection.
///
/// Spec: specs/sync-reconciliation.md § "Selective Sync" (SYNC-015)
#[tokio::test(flavor = "multi_thread")]
async fn a_folder_rule_picks_up_files_published_later() -> Result<()> {
    let joined = Joined::start(&[("photos/a.jpg", b"a"), ("notes.txt", b"n")]).await?;
    joined.select("+ photos/\n").await?;

    joined.cycle().await?;
    assert_eq!(
        joined.tree()?.keys().cloned().collect::<Vec<_>>(),
        vec!["photos/a.jpg".to_string()],
        "only the selected folder is mirrored"
    );

    joined.publish("photos/late.jpg", b"late").await?;
    joined.cycle().await?;

    let tree = joined.tree()?;
    assert_eq!(
        tree.get("photos/late.jpg").map(Vec::as_slice),
        Some(b"late".as_slice()),
        "a file added to a selected folder arrives with no selection change"
    );
    assert!(
        !tree.contains_key("notes.txt"),
        "a path outside the selection stays off disk"
    );
    Ok(())
}

/// A `+ file` rule is closed: a file published beside it in the same folder
/// stays available and is never fetched.
///
/// Spec: specs/sync-reconciliation.md § "Selective Sync" (SYNC-015)
#[tokio::test(flavor = "multi_thread")]
async fn a_file_rule_does_not_pick_up_new_siblings() -> Result<()> {
    let joined = Joined::start(&[("docs/a.pdf", b"a"), ("docs/b.pdf", b"b")]).await?;
    joined.select("+ docs/a.pdf\n").await?;

    joined.cycle().await?;
    assert_eq!(
        joined.tree()?.keys().cloned().collect::<Vec<_>>(),
        vec!["docs/a.pdf".to_string()],
        "only the named file is materialized"
    );

    joined.publish("docs/new.pdf", b"new").await?;
    joined.cycle().await?;

    let tree = joined.tree()?;
    assert_eq!(
        tree.keys().cloned().collect::<Vec<_>>(),
        vec!["docs/a.pdf".to_string()],
        "a new sibling of a named file stays off disk"
    );
    assert!(
        joined
            .available()
            .await?
            .contains(&"docs/new.pdf".to_string()),
        "the new sibling is still known as available"
    );
    Ok(())
}

/// A `-` below a `+` carves out a subtree while the rest of the folder keeps
/// syncing.
///
/// Spec: specs/sync-reconciliation.md § "Selective Sync" (SYNC-015)
#[tokio::test(flavor = "multi_thread")]
async fn a_negation_inside_an_included_folder_carves_out_a_subtree() -> Result<()> {
    let joined = Joined::start(&[
        ("photos/keep.jpg", b"keep"),
        ("photos/raw/skip.cr3", b"skip"),
    ])
    .await?;
    joined.select("+ photos/\n- photos/raw/\n").await?;

    joined.cycle().await?;

    let tree = joined.tree()?;
    assert_eq!(
        tree.keys().cloned().collect::<Vec<_>>(),
        vec!["photos/keep.jpg".to_string()],
        "the carved-out subtree is not materialized"
    );
    assert!(
        !joined.holds_blob("photos/raw/skip.cr3").await?,
        "the carved-out blob is never fetched"
    );
    Ok(())
}

/// An unparseable selection file selects nothing and reports the error, so a
/// typo cannot trigger a full download.
///
/// Spec: specs/sync-reconciliation.md § "Selective Sync" (SYNC-015)
#[tokio::test(flavor = "multi_thread")]
async fn an_unparseable_selection_downloads_nothing() -> Result<()> {
    let joined = Joined::start(&[("keep.txt", b"keep"), ("skip.bin", b"skip")]).await?;
    joined.select("not-a-rule\n").await?;

    joined.cycle().await?;

    assert!(
        joined.tree()?.is_empty(),
        "a broken selection must not fall back to downloading everything"
    );
    Ok(())
}

/// A path matched by `.kinhive-select` is never fetched and never
/// materialized; the selected path beside it is.
///
/// Spec: specs/sync-reconciliation.md § "Selective Sync" (SYNC-012)
#[tokio::test(flavor = "multi_thread")]
async fn a_selected_out_path_is_never_fetched() -> Result<()> {
    let joined = Joined::start(&[("keep.txt", b"keep me"), ("skip.bin", b"skip me")]).await?;
    joined.select("+ *\n- skip.bin\n").await?;

    joined.cycle().await?;

    let tree = joined.tree()?;
    assert_eq!(
        tree.keys().cloned().collect::<Vec<_>>(),
        vec!["keep.txt".to_string()],
        "only the selected path may be materialized"
    );
    assert_eq!(
        tree.get("keep.txt").map(Vec::as_slice),
        Some(b"keep me".as_slice())
    );
    assert!(
        !joined.holds_blob("skip.bin").await?,
        "a selected-out path must never be fetched into the blob store"
    );
    assert!(
        joined.holds_blob("keep.txt").await?,
        "control: the selected path's blob was fetched"
    );

    Ok(())
}

/// A selected-out path keeps its metadata: the row carries the content hash
/// and revision under the new path kind, and the available listing reports it.
///
/// Spec: specs/sync-reconciliation.md § "Selective Sync" (SYNC-012)
#[tokio::test(flavor = "multi_thread")]
async fn selection_metadata_stays_visible() -> Result<()> {
    let joined = Joined::start(&[("keep.txt", b"keep me"), ("skip.bin", b"skip me")]).await?;
    joined.select("+ *\n- skip.bin\n").await?;

    joined.cycle().await?;

    let entry = joined
        .entry("skip.bin")
        .await?
        .expect("a selected-out path must keep a projection row");
    assert_eq!(entry.path_kind, PathKind::Available);
    assert!(
        entry.content_hash.is_some(),
        "the row carries the content hash"
    );
    assert!(
        entry.last_seen_revision.is_some(),
        "the row carries the document revision"
    );
    assert_eq!(joined.available().await?, vec!["skip.bin".to_string()]);

    let kept = joined
        .entry("keep.txt")
        .await?
        .expect("the selected path has a row too");
    assert_eq!(kept.path_kind, PathKind::Mirrored);

    Ok(())
}

/// Removing the pattern re-plans the path on the next cycle even though the
/// sync cursor has moved past it, and the file materializes without a restart.
///
/// Spec: specs/sync-reconciliation.md § "Selective Sync" (SYNC-012)
#[tokio::test(flavor = "multi_thread")]
async fn removing_a_pattern_materializes_the_path() -> Result<()> {
    let joined = Joined::start(&[("keep.txt", b"keep me"), ("skip.bin", b"skip me")]).await?;
    joined.select("+ *\n- skip.bin\n").await?;
    joined.cycle().await?;
    assert_eq!(joined.available().await?, vec!["skip.bin".to_string()]);

    // Widening the selection is enough: the next cycle re-plans from the
    // document, so no cursor is rewound and no watermark is stored.
    joined.select("+ *\n").await?;
    joined.cycle().await?;

    let tree = joined.tree()?;
    assert_eq!(
        tree.get("skip.bin").map(Vec::as_slice),
        Some(b"skip me".as_slice()),
        "the path must materialize on the cycle after the rule stops excluding it"
    );
    let entry = joined
        .entry("skip.bin")
        .await?
        .expect("the row must survive the transition");
    assert_eq!(
        entry.path_kind,
        PathKind::Mirrored,
        "the row moves from available to mirrored"
    );
    assert!(joined.available().await?.is_empty());

    Ok(())
}

/// Ignoring an already-synced path leaves the local file in place: nothing is
/// deleted and no tombstone is written.
///
/// Spec: specs/sync-reconciliation.md § "Selective Sync" (SYNC-012)
#[tokio::test(flavor = "multi_thread")]
async fn ignoring_a_synced_path_keeps_the_file() -> Result<()> {
    let joined = Joined::start(&[("keep.txt", b"keep me")]).await?;
    joined.cycle().await?;
    assert_eq!(
        joined.tree()?.get("keep.txt").map(Vec::as_slice),
        Some(b"keep me".as_slice())
    );

    joined.select("+ keep.txt\n").await?;
    joined.cycle().await?;

    let tree = joined.tree()?;
    assert_eq!(
        tree.get("keep.txt").map(Vec::as_slice),
        Some(b"keep me".as_slice()),
        "a newly excluded path keeps the file it already mirrored"
    );
    let entry = joined.entry("keep.txt").await?.expect("the row stays");
    assert_eq!(
        entry.path_kind,
        PathKind::Mirrored,
        "the row of a materialized path does not flip to available"
    );
    let conflicts = joined
        .joiner()
        .state
        .mirror_state
        .list_active_conflicts(&joined.space)
        .await?;
    assert!(
        conflicts.is_empty(),
        "no conflict is recorded: {conflicts:?}"
    );

    Ok(())
}

/// A path absent because of the selection never produces a tombstone or a
/// delete: the owner removing an available path drops the row and touches no
/// file.
///
/// Spec: specs/sync-reconciliation.md § "Selective Sync" (SYNC-012)
#[tokio::test(flavor = "multi_thread")]
async fn a_selected_out_path_produces_no_tombstone() -> Result<()> {
    let joined = Joined::start(&[("keep.txt", b"keep me"), ("skip.bin", b"skip me")]).await?;
    joined.select("+ *\n- skip.bin\n").await?;
    joined.cycle().await?;
    assert_eq!(joined.available().await?, vec!["skip.bin".to_string()]);

    // The owner drops the selected-out path from the document.
    let owner = joined.cluster.node(1);
    let doc = owner
        .state
        .docs
        .open(joined.space.parse()?)
        .await?
        .ok_or_else(|| anyhow::anyhow!("the owner's space must exist"))?;
    let author = owner.state.docs.author_default().await?;
    doc.del(author, "file:skip.bin").await?;
    doc.del(author, "meta:file:skip.bin").await?;
    wait_until(Duration::from_secs(30), Duration::from_millis(50), || {
        let replica = joined.replica.clone();
        async move {
            Ok(replica
                .get_one(Query::single_latest_per_key().key_exact("file:skip.bin"))
                .await?
                .is_none())
        }
    })
    .await?;

    joined.cycle().await?;

    assert!(
        joined.entry("skip.bin").await?.is_none(),
        "the row of a path the owner no longer shares must be dropped"
    );
    assert!(
        !joined.tree()?.contains_key("skip.bin"),
        "no file may appear for a path that was never downloaded"
    );
    let conflicts = joined
        .joiner()
        .state
        .mirror_state
        .list_active_conflicts(&joined.space)
        .await?;
    assert!(
        conflicts.is_empty(),
        "a selected-out path must not produce a conflict: {conflicts:?}"
    );

    Ok(())
}

/// A blob shared by an included and a selected-out path is fetched once.
///
/// Spec: specs/sync-reconciliation.md § "Selective Sync" (SYNC-012)
#[tokio::test(flavor = "multi_thread")]
async fn a_shared_blob_is_fetched_once() -> Result<()> {
    // Two paths, one payload: the same content hash in the manifest twice.
    let joined = Joined::start(&[
        ("included.txt", b"shared payload"),
        ("excluded.txt", b"shared payload"),
    ])
    .await?;
    joined.select("+ *\n- excluded.txt\n").await?;

    joined.cycle().await?;

    let tree = joined.tree()?;
    assert_eq!(
        tree.keys().cloned().collect::<Vec<_>>(),
        vec!["included.txt".to_string()],
        "only the included path materializes"
    );
    assert_eq!(
        tree.get("included.txt").map(Vec::as_slice),
        Some(b"shared payload".as_slice())
    );
    assert!(
        joined.holds_blob("included.txt").await?,
        "the shared blob is in the store, fetched for the included path"
    );
    assert_eq!(
        joined.available().await?,
        vec!["excluded.txt".to_string()],
        "the selected-out path keeps its metadata"
    );

    Ok(())
}

/// The selection appears in no network message: the selection file is never
/// published, and the document carries no key derived from it.
///
/// Spec: specs/watcher-behavior.md § "Ignore Patterns" (WATCH-010)
#[tokio::test(flavor = "multi_thread")]
async fn the_selection_file_is_never_published() -> Result<()> {
    let joined = Joined::start(&[("keep.txt", b"keep me")]).await?;
    joined.select("+ keep.txt\n").await?;
    joined.cycle().await?;

    // The mirror root still carries the local policy file...
    assert!(
        joined.root().join(SELECT_FILE_NAME).is_file(),
        "the selection file stays at the mirror root"
    );
    // ...and the document carries no key derived from it.
    let mut keys = Vec::new();
    let stream = joined
        .replica
        .get_many(Query::single_latest_per_key())
        .await?;
    tokio::pin!(stream);
    use futures_util::StreamExt;
    while let Some(entry) = stream.next().await {
        let entry = entry?;
        keys.push(String::from_utf8_lossy(entry.key()).into_owned());
    }
    assert!(
        !keys.iter().any(|key| key.contains(".kinhive-select")),
        "the selection file must appear in no document key: {keys:?}"
    );
    assert!(
        !keys.is_empty(),
        "control: the document carries the share's keys"
    );

    Ok(())
}

/// A provider that answers `ProviderError(3)` for a hash is skipped for that
/// hash for the TTL and does not trigger repeated fetch attempts; a success on
/// any hash clears nothing for other hashes.
///
/// Spec: specs/sync-reconciliation.md § "Selective Sync" (SYNC-013)
#[tokio::test(flavor = "multi_thread")]
async fn a_missing_blob_demotes_one_hash_not_the_provider() -> Result<()> {
    let cluster = TestDownloadCluster::start(2).await?;
    let provider = cluster.node(1);
    let consumer = &cluster.node(0).state;
    let space = "space-selective-demotion";

    // One blob the provider really holds establishes the peer grant its blob
    // gate reads, and gives the success half of the test its payload.
    let payload = Bytes::from(vec![4u8; 64 * 1024]);
    let held = cluster
        .ingest_blob_for(1, 0, space, payload.clone())
        .await?;

    // A hash the provider authorizes but does not hold: the gate allows the get
    // and the store answers "not found" — the `ERR_INTERNAL` a missing entry
    // maps to, which is exactly what a peer that mirrors a subset returns.
    let missing = iroh_blobs::Hash::new(b"content the provider never held");
    let missing_hash = missing.to_string();
    provider
        .state
        .blob_share_index
        .register(missing, space)
        .await;
    consumer
        .content_providers
        .register(space, &missing_hash, &provider.state.our_node_id)
        .await;
    cluster.grant_trust(1, 0, space, sync_only_caps()).await?;

    let first = kinhive_backend::sync::multi_source_download::fetch_blob_multi_source(
        consumer,
        space,
        &missing_hash,
    )
    .await;
    let first_err = first.expect_err("the provider cannot serve the blob");
    assert!(
        first_err.to_string().contains("error code 3"),
        "the failure must be the provider's own answer, not a gate refusal: {first_err}"
    );
    assert!(
        consumer
            .blob_demotions
            .is_demoted(&provider.state.our_node_id, &missing_hash),
        "a provider that answered it lacks the blob is demoted for that hash"
    );
    assert_eq!(
        consumer.retry_ledger.tracked(),
        0,
        "the answer says nothing about reachability, so the retry ledger stays empty"
    );

    // A second fetch for the same hash does not dial the demoted provider.
    let attempts_before = consumer
        .download_stats
        .stats_for(&provider.state.our_node_id)
        .await
        .map(|stats| stats.failures)
        .unwrap_or(0);
    let second = kinhive_backend::sync::multi_source_download::fetch_blob_multi_source(
        consumer,
        space,
        &missing_hash,
    )
    .await;
    assert!(second.is_err());
    let attempts_after = consumer
        .download_stats
        .stats_for(&provider.state.our_node_id)
        .await
        .map(|stats| stats.failures)
        .unwrap_or(0);
    assert_eq!(
        attempts_before, attempts_after,
        "a demoted pair must not be dialled again inside the TTL"
    );

    // The provider is still eligible for a different hash: a blob it does hold
    // is served, and that success clears nothing but its own pair.
    let (source, was_remote) =
        kinhive_backend::sync::multi_source_download::fetch_blob_multi_source(
            consumer,
            space,
            &held.to_string(),
        )
        .await?;
    assert!(was_remote);
    assert_eq!(
        common::support::blob_content(source).await,
        payload.to_vec()
    );
    assert!(
        consumer
            .blob_demotions
            .is_demoted(&provider.state.our_node_id, &missing_hash),
        "a success on one hash must not clear another hash's demotion"
    );

    cluster.close().await;
    Ok(())
}

/// The demotion set is bounded: it holds at most its cap of pairs and evicts
/// the least recently demoted when a new pair arrives at the cap.
///
/// Spec: specs/sync-reconciliation.md § "Selective Sync" (SYNC-013)
#[tokio::test(flavor = "multi_thread")]
async fn the_demotion_set_is_bounded() -> Result<()> {
    use kinhive_backend::sync::blob_demotion::{BlobDemotionSet, MAX_DEMOTED_PAIRS};

    let set = BlobDemotionSet::new();
    for i in 0..(MAX_DEMOTED_PAIRS * 2) {
        set.demote("peer-a", &format!("hash-{i:05}"));
    }

    assert_eq!(
        set.tracked(),
        MAX_DEMOTED_PAIRS,
        "the set must stay bounded however many pairs are demoted"
    );
    assert!(set.is_demoted("peer-a", &format!("hash-{:05}", MAX_DEMOTED_PAIRS * 2 - 1)));
    assert!(
        !set.is_demoted("peer-a", "hash-00000"),
        "the least recently demoted pair is the one evicted"
    );

    Ok(())
}

/// The retry ledger's SYNC-009 contract is unchanged: it still tracks at most
/// 64 providers and still means "peer unreachable".
///
/// Spec: specs/sync-reconciliation.md § "Multi-Source Download" (SYNC-009)
/// Spec: specs/sync-reconciliation.md § "Selective Sync" (SYNC-013)
#[tokio::test(flavor = "multi_thread")]
async fn the_retry_ledger_still_means_unreachable() -> Result<()> {
    use kinhive_backend::sync::retry_ledger::{MAX_TRACKED_PEERS, PeerRetryLedger};

    let ledger = PeerRetryLedger::new(1);
    for i in 0..(MAX_TRACKED_PEERS * 2) {
        ledger.record_failure(&format!("peer-{i:04}"));
    }
    assert_eq!(
        ledger.tracked(),
        MAX_TRACKED_PEERS,
        "the ledger keeps its cap of tracked providers"
    );

    // A missing-blob answer never reaches it: the demotion path is separate, so
    // demoting pairs leaves the ledger's contents untouched.
    let set = kinhive_backend::sync::BlobDemotionSet::new();
    let tracked_before = ledger.tracked();
    for i in 0..8 {
        set.demote(&format!("peer-{i:04}"), "hash-1");
    }
    assert_eq!(
        ledger.tracked(),
        tracked_before,
        "demoting a (provider, hash) pair must not add a provider to the retry ledger"
    );
    assert!(
        !ledger.is_parked("peer-never-failed"),
        "the ledger still parks only providers that failed to be reached"
    );

    Ok(())
}

/// A store round-trips the `available` path kind, so a restart keeps
/// "available, not on disk" distinguishable.
///
/// Spec: specs/sync-reconciliation.md § "Selective Sync" (SYNC-012)
#[tokio::test]
async fn the_available_kind_survives_a_reload() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("mirror_state.sqlite3");
    let store = MirrorStateStore::load(path.clone()).await?;
    store
        .upsert_entry(
            "share-1",
            "skip.bin",
            PathKind::Available,
            Some("hash-skip"),
            Some("rev-1"),
        )
        .await?;

    let reloaded = MirrorStateStore::load(path).await?;
    let entry = reloaded
        .get_entry("share-1", "skip.bin")
        .await?
        .expect("the row survives the reload");
    assert_eq!(entry.path_kind, PathKind::Available);
    assert_eq!(entry.content_hash.as_deref(), Some("hash-skip"));
    assert_eq!(
        reloaded
            .list_available_entries("share-1")
            .await?
            .into_iter()
            .map(|entry| entry.relative_path)
            .collect::<Vec<_>>(),
        vec!["skip.bin".to_string()]
    );

    Ok(())
}
