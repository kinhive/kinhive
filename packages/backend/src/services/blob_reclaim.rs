//! Blob reclamation for a removed Space.
//!
//! Removing a Space drops its document and local state, which releases its
//! references: the bytes stay in the blob store. Reclamation deletes exactly the
//! hashes the removed Space referenced and no surviving Space references — see
//! `specs/space-identity.md` § "Space Removal" (SPACE-009, SPACE-010).
//!
//! ## Execution
//!
//! iroh-blobs deletes blobs only through its garbage collector, configured when
//! the store is loaded and executed on an interval: the crate exposes no
//! one-shot mark-and-sweep call. A removal therefore stages its candidate hashes
//! in `pending_blob_reclaims`, and the collector's protect callback turns them
//! into one run's live set — every stored hash except those candidates. With
//! nothing staged the callback aborts the run, so no blob is deleted without a
//! removal behind it, and no reclamation work happens on the request path.
//!
//! A later run confirms the sweep: the candidates are gone from the store, or
//! the ones left are protected, and the staged plan is cleared.
//!
//! ## Protection
//!
//! Candidates are staged before the Space's local state is deleted, so an
//! interrupted reclamation resumes at the next startup. The live set is
//! recomputed for every run from the store as it is at that moment: a candidate
//! that a surviving document references, or that a tag holds (an in-flight
//! transfer's temporary tag included), is not removed. A run is never executed
//! when those references cannot be enumerated — the reclamation aborts and the
//! bytes stay.
//!
//! What reclamation does not do: sweep blobs orphaned by any other path. A blob
//! with no removal behind it is never touched.

use std::collections::{HashMap, HashSet};
use std::str::FromStr;
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use anyhow::{Context, Result};
use futures_util::StreamExt;
use iroh_blobs::api::proto::BlobStatus;
use iroh_blobs::store::{GcConfig, ProtectCb, ProtectOutcome};
use iroh_blobs::{Hash, HashAndFormat};
use iroh_docs::store::Query;

use crate::AppState;

/// Interval of the garbage collector that runs staged reclamations.
///
/// A removal reaches the store through the collector, so this bounds reclamation
/// latency: one run sweeps, the next one confirms and clears the plan.
pub const SWEEP_INTERVAL: Duration = Duration::from_secs(2);

/// A candidate that survives this many runs is held by something a sweep cannot
/// remove; the reclamation gives up rather than sweep forever.
const MAX_RUNS_PER_SHARE: u32 = 3;

/// Turns staged removal candidates into garbage-collector live sets.
pub struct BlobReclaim {
    /// Set once the application state exists; the collector callback runs on the
    /// blob store's own runtime from the moment the store is loaded.
    state: Mutex<Option<Weak<AppState>>>,
    /// Runs already spent on a share, so a stuck candidate cannot loop.
    runs: Mutex<HashMap<String, u32>>,
}

impl Default for BlobReclaim {
    fn default() -> Self {
        Self::new()
    }
}

impl BlobReclaim {
    pub fn new() -> Self {
        Self {
            state: Mutex::new(None),
            runs: Mutex::new(HashMap::new()),
        }
    }

    /// Garbage-collector configuration that runs staged reclamations.
    pub fn gc_config(self: &Arc<Self>) -> GcConfig {
        let reclaim = Arc::clone(self);
        let add_protected: ProtectCb = Arc::new(move |live| {
            let reclaim = Arc::clone(&reclaim);
            Box::pin(async move { reclaim.protect(live).await })
        });
        GcConfig {
            interval: SWEEP_INTERVAL,
            add_protected: Some(add_protected),
        }
    }

    /// Hands the reclamation the application state a run reads.
    pub fn attach(&self, state: &Arc<AppState>) {
        if let Ok(mut slot) = self.state.lock() {
            *slot = Some(Arc::downgrade(state));
        }
    }

    fn state(&self) -> Option<Arc<AppState>> {
        self.state.lock().ok()?.as_ref()?.upgrade()
    }

    /// Live set of one collector run, or `Abort` when the run must not happen.
    ///
    /// The enumeration runs as its own task: the collector requires the
    /// callback's future to be `Sync`, and no iroh future is.
    async fn protect(self: &Arc<Self>, live: &mut HashSet<Hash>) -> ProtectOutcome {
        let Some(state) = self.state() else {
            return ProtectOutcome::Abort;
        };
        let reclaim = Arc::clone(self);
        let plan = tokio::spawn(async move { reclaim.plan(&state).await });

        match plan.await {
            Ok(Ok(Some(protect))) => {
                live.extend(protect);
                ProtectOutcome::Continue
            }
            Ok(Ok(None)) => ProtectOutcome::Abort,
            Ok(Err(err)) => {
                tracing::error!(
                    error = %err,
                    "blob reclamation: run skipped, bytes stay in the store"
                );
                ProtectOutcome::Abort
            }
            Err(err) => {
                tracing::error!(error = %err, "blob reclamation: plan task failed");
                ProtectOutcome::Abort
            }
        }
    }

    async fn plan(&self, state: &Arc<AppState>) -> Result<Option<HashSet<Hash>>> {
        let share_id = match state.mirror_state.list_pending_reclaim_shares().await? {
            shares if shares.is_empty() => return Ok(None),
            shares => shares[0].clone(),
        };
        let staged = state.mirror_state.list_pending_reclaims(&share_id).await?;
        let mut candidates = HashSet::new();
        for raw in staged {
            match Hash::from_str(&raw) {
                Ok(hash) if hash != Hash::EMPTY => {
                    candidates.insert(hash);
                }
                _ => tracing::warn!(
                    share_id = %share_id,
                    hash = %raw,
                    "blob reclamation: unparsable hash"
                ),
            }
        }
        if candidates.is_empty() {
            state.mirror_state.clear_pending_reclaims(&share_id).await?;
            return Ok(None);
        }

        // Hashes anything living still points at: surviving documents and the
        // store's own tags (an in-flight transfer holds a temporary one).
        let mut referenced = document_hashes(state).await?;
        referenced.extend(tag_hashes(state).await?);

        let stored = stored_hashes(state).await?;
        let present: HashSet<Hash> = candidates.intersection(&stored).copied().collect();
        let deletable: HashSet<Hash> = present.difference(&referenced).copied().collect();
        let kept = present.len() - deletable.len();

        if deletable.is_empty() {
            state.mirror_state.clear_pending_reclaims(&share_id).await?;
            self.forget(&share_id);
            tracing::info!(
                share_id = %share_id,
                reclaimed = candidates.len() - present.len(),
                kept,
                "blob reclamation: finished, content is still referenced"
            );
            return Ok(None);
        }
        if self.record_run(&share_id) > MAX_RUNS_PER_SHARE {
            state.mirror_state.clear_pending_reclaims(&share_id).await?;
            self.forget(&share_id);
            tracing::warn!(
                share_id = %share_id,
                kept,
                "blob reclamation: giving up on candidates the store keeps"
            );
            return Ok(None);
        }

        let bytes = blob_bytes(state, &deletable).await;
        tracing::info!(
            share_id = %share_id,
            blobs = deletable.len(),
            bytes,
            "blob reclamation: sweeping removed space content"
        );
        let mut protect = stored;
        for hash in &deletable {
            protect.remove(hash);
        }
        Ok(Some(protect))
    }

    fn record_run(&self, share_id: &str) -> u32 {
        let Ok(mut runs) = self.runs.lock() else {
            return MAX_RUNS_PER_SHARE;
        };
        let count = runs.entry(share_id.to_owned()).or_insert(0);
        *count += 1;
        *count
    }

    fn forget(&self, share_id: &str) {
        if let Ok(mut runs) = self.runs.lock() {
            runs.remove(share_id);
        }
    }
}

/// Collects every blob hash the Space references: the content entries its
/// manifest of record holds plus the content hashes its mirror projection
/// recorded.
///
/// Runs before the Space's local state is deleted; the result is staged by
/// [`stage`] so an interrupted reclamation resumes after a restart.
pub async fn capture_space_hashes(state: &AppState, share_id: &str) -> Result<Vec<Hash>> {
    let space_id = share_id
        .parse::<crate::domain::space::SpaceId>()
        .with_context(|| format!("invalid share id {share_id}"))?;
    let doc = state
        .docs
        .open(crate::doc_keys::namespace_from_space_id(space_id))
        .await?
        .ok_or_else(|| anyhow::anyhow!("share {share_id} has no local document"))?;

    let mut hashes = HashSet::new();
    let stream = doc.get_many(Query::single_latest_per_key()).await?;
    tokio::pin!(stream);
    while let Some(entry) = stream.next().await {
        let hash = entry?.content_hash();
        if hash != Hash::EMPTY {
            hashes.insert(hash);
        }
    }
    for raw in state.mirror_state.list_referenced_hashes(share_id).await? {
        if let Ok(hash) = Hash::from_str(&raw)
            && hash != Hash::EMPTY
        {
            hashes.insert(hash);
        }
    }

    let mut hashes: Vec<Hash> = hashes.into_iter().collect();
    hashes.sort_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
    Ok(hashes)
}

/// Persists a removal's candidates, so the reclamation can run after the Space's
/// local state is gone — and after a restart.
pub async fn stage(state: &AppState, share_id: &str, hashes: &[Hash]) -> Result<()> {
    let raw: Vec<String> = hashes.iter().map(|hash| hash.to_string()).collect();
    state
        .mirror_state
        .stage_blob_reclaim(share_id, &raw)
        .await?;
    tracing::info!(
        share_id,
        hashes = raw.len(),
        "staged blob reclamation for a removed space"
    );
    Ok(())
}

/// Every hash a surviving document references. Any failure aborts the caller:
/// a sweep with an incomplete reference set would delete live content.
async fn document_hashes(state: &AppState) -> Result<HashSet<Hash>> {
    let mut hashes = HashSet::new();
    let mut docs = state.docs.list().await?;
    while let Some(item) = docs.next().await {
        let (doc_id, _capability) = item?;
        let Some(doc) = state.docs.open(doc_id).await? else {
            // A namespace in the store without a replica (the removed Space) has
            // no readable manifest and therefore nothing left to reference.
            tracing::warn!(%doc_id, "blob reclamation: listed namespace has no replica");
            continue;
        };
        let stream = doc.get_many(Query::single_latest_per_key()).await?;
        tokio::pin!(stream);
        while let Some(entry) = stream.next().await {
            let hash = entry?.content_hash();
            if hash != Hash::EMPTY {
                hashes.insert(hash);
            }
        }
    }
    Ok(hashes)
}

async fn stored_hashes(state: &AppState) -> Result<HashSet<Hash>> {
    let mut hashes = HashSet::new();
    let mut stream = state.blobs.blobs().list().stream().await?;
    while let Some(hash) = stream.next().await {
        hashes.insert(hash?);
    }
    Ok(hashes)
}

async fn tag_hashes(state: &AppState) -> Result<HashSet<Hash>> {
    let mut hashes = HashSet::new();
    let mut tags = state.blobs.tags().list().await?;
    while let Some(tag) = tags.next().await {
        hashes.insert(tag?.hash_and_format().hash);
    }
    let mut temp_tags = state.blobs.tags().list_temp_tags().await?;
    while let Some(HashAndFormat { hash, .. }) = temp_tags.next().await {
        hashes.insert(hash);
    }
    Ok(hashes)
}

async fn blob_bytes(state: &AppState, hashes: &HashSet<Hash>) -> u64 {
    let mut total = 0;
    for hash in hashes {
        if let Ok(BlobStatus::Complete { size }) = state.blobs.blobs().status(*hash).await {
            total += size;
        }
    }
    total
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicU64;

    use bytes::Bytes;
    use iroh::Endpoint;
    use iroh::protocol::ProtocolHandler;
    use iroh_blobs::store::mem::MemStore;
    use iroh_docs::protocol::Docs;
    use iroh_gossip::net::Gossip;
    use tempfile::{TempDir, tempdir};

    use super::*;
    use crate::activity::ActivityStore;
    use crate::auth::AuthHook;
    use crate::config::AppConfig;
    use crate::mirror_state::{MirrorStateStore, PathKind};
    use crate::store::ticket_store::SqliteTicketStore;
    use crate::sync::ReadSyncManager;
    use crate::ticket_policy::TicketPolicyEngine;

    struct TestState {
        _dir: TempDir,
        docs: Docs,
        state: Arc<AppState>,
    }

    impl TestState {
        async fn new() -> anyhow::Result<Self> {
            let dir = tempdir()?;
            let path = dir.path();

            let auth_hook = AuthHook::new();
            let endpoint = Endpoint::builder(iroh::endpoint::presets::N0)
                .relay_mode(iroh::RelayMode::Disabled)
                .hooks(auth_hook.clone())
                .bind()
                .await?;

            // MemStore with no GcConfig ensures no background sweep loop races with `plan()`.
            let blobs: iroh_blobs::api::Store = MemStore::new().into();
            let gossip = Gossip::builder().spawn(endpoint.clone());
            let docs = Docs::memory()
                .spawn(endpoint.clone(), blobs.clone(), gossip)
                .await?;
            let docs_api = Arc::new(docs.api().clone());

            let mirror_state =
                Arc::new(MirrorStateStore::load(path.join("mirror_state.sqlite3")).await?);
            let ticket_store =
                Arc::new(SqliteTicketStore::load(path.join("tickets.sqlite3")).await?);
            let policy_engine = Arc::new(TicketPolicyEngine::new().map_err(anyhow::Error::msg)?);

            let blob_share_index = crate::blob_auth::BlobShareIndex::new();
            let watchers = crate::fs::WatcherManager::new(
                docs_api.clone(),
                mirror_state.clone(),
                blob_share_index.clone(),
            );
            let read_sync = Arc::new(ReadSyncManager::new());

            let config = AppConfig::default();
            let content_fetcher =
                crate::sync::multi_source_download::ContentFetcher::new(&endpoint, &config);

            let state = Arc::new(AppState {
                our_node_id: endpoint.id().to_string(),
                endpoint,
                docs: docs_api,
                blobs,
                watchers,
                auth: auth_hook,
                mirror_state,
                read_sync,
                ticket_store,
                policy_engine,
                activity_store: Arc::new(tokio::sync::Mutex::new(ActivityStore::new(200))),
                diagnostics_client_events: crate::store::diagnostics::DiagnosticsClientEvents::new(
                    100,
                ),
                ticket_seq: Arc::new(AtomicU64::new(1)),
                content_providers:
                    crate::store::content_provider_registry::ContentProviderRegistry::new(),
                download_stats: crate::store::content_provider_registry::DownloadStatsTracker::new(
                ),
                content_fetcher,
                blob_share_index,
                data_dir: path.to_path_buf(),
                retry_ledger: crate::sync::PeerRetryLedger::new(config.provider_failure_threshold),
                blob_demotions: crate::sync::BlobDemotionSet::new(),
                expiry_notify: Arc::new(tokio::sync::Notify::new()),
                compaction_tracker: Arc::new(crate::services::compaction::IdleTracker::new()),
                config,
            });

            Ok(Self {
                _dir: dir,
                docs,
                state,
            })
        }

        async fn add_unreferenced_blob(&self, payload: &'static [u8]) -> anyhow::Result<Hash> {
            let tag = self
                .state
                .blobs
                .add_bytes(Bytes::from_static(payload))
                .temp_tag()
                .await?;
            let hash = tag.hash();
            drop(tag);
            Ok(hash)
        }

        async fn cleanup(self) {
            let _ = self.docs.shutdown().await;
            self.state.endpoint.close().await;
        }
    }

    #[tokio::test]
    async fn plan_returns_none_when_no_shares_staged() -> anyhow::Result<()> {
        let test = TestState::new().await?;
        let reclaim = BlobReclaim::new();

        assert!(reclaim.plan(&test.state).await?.is_none());

        test.cleanup().await;
        Ok(())
    }

    #[tokio::test]
    async fn plan_skips_empty_and_unparsable_hashes_and_clears_share() -> anyhow::Result<()> {
        let test = TestState::new().await?;
        let reclaim = BlobReclaim::new();

        test.state
            .mirror_state
            .stage_blob_reclaim(
                "share-bad",
                &[Hash::EMPTY.to_string(), "z".repeat(64), "!".repeat(52)],
            )
            .await?;

        assert!(reclaim.plan(&test.state).await?.is_none());
        assert!(
            test.state
                .mirror_state
                .list_pending_reclaim_shares()
                .await?
                .is_empty(),
            "invalid-only candidates must clear pending_blob_reclaims for the share"
        );

        // Verify the run budget for `"share-bad"` was NOT consumed: re-staging a valid
        // unreferenced blob still gets all MAX_RUNS_PER_SHARE (3) runs.
        let valid_hash = test.add_unreferenced_blob(b"valid-after-bad").await?;
        stage(&test.state, "share-bad", &[valid_hash]).await?;
        for run in 1..=MAX_RUNS_PER_SHARE {
            let protect = reclaim
                .plan(&test.state)
                .await?
                .unwrap_or_else(|| panic!("expected Some(protect) on run {run}"));
            assert!(!protect.contains(&valid_hash));
        }

        test.cleanup().await;
        Ok(())
    }

    #[tokio::test]
    async fn plan_keeps_unrelated_and_referenced_blobs_and_excludes_only_deletable()
    -> anyhow::Result<()> {
        let test = TestState::new().await?;
        let reclaim = Arc::new(BlobReclaim::new());

        let unreferenced_candidate = test
            .add_unreferenced_blob(b"unreferenced-candidate")
            .await?;

        // Blob referenced by a surviving document.
        let doc = test.state.docs.create().await?;
        let author = test.state.docs.author_default().await?;
        let doc_referenced_candidate = doc
            .set_bytes(
                author,
                b"file:keep.bin".to_vec(),
                Bytes::from_static(b"doc-referenced-payload"),
            )
            .await?;

        // Blob held by a persistent tag.
        let persistent_tag_candidate = test
            .add_unreferenced_blob(b"persistent-tag-payload")
            .await?;
        test.state
            .blobs
            .tags()
            .set("keep-persistent", persistent_tag_candidate)
            .await?;

        // Blob held by a live TempTag (e.g. in-flight transfer).
        let live_temp_tag = test
            .state
            .blobs
            .add_bytes(Bytes::from_static(b"temp-tag-payload"))
            .temp_tag()
            .await?;
        let temp_tag_candidate = live_temp_tag.hash();

        // Unrelated blob stored in MemStore, NOT staged for removal.
        let unrelated_blob = test
            .add_unreferenced_blob(b"unrelated-blob-payload")
            .await?;

        stage(
            &test.state,
            "share-mixed",
            &[
                unreferenced_candidate,
                doc_referenced_candidate,
                persistent_tag_candidate,
                temp_tag_candidate,
            ],
        )
        .await?;

        let protect = reclaim
            .plan(&test.state)
            .await?
            .expect("expected live set excluding deletable candidate");

        assert!(!protect.contains(&unreferenced_candidate));
        assert!(protect.contains(&doc_referenced_candidate));
        assert!(protect.contains(&persistent_tag_candidate));
        assert!(protect.contains(&temp_tag_candidate));
        assert!(protect.contains(&unrelated_blob));

        // Unattached BlobReclaim::protect() must Abort.
        let unattached = Arc::new(BlobReclaim::new());
        let mut live_unattached = HashSet::new();
        assert!(matches!(
            unattached.protect(&mut live_unattached).await,
            ProtectOutcome::Abort
        ));
        assert!(live_unattached.is_empty());

        // Attached BlobReclaim::protect() returns Continue and populates `live` identically.
        reclaim.attach(&test.state);
        let mut live_attached = HashSet::new();
        assert!(matches!(
            reclaim.protect(&mut live_attached).await,
            ProtectOutcome::Continue
        ));
        assert!(!live_attached.contains(&unreferenced_candidate));
        assert!(live_attached.contains(&doc_referenced_candidate));
        assert!(live_attached.contains(&persistent_tag_candidate));
        assert!(live_attached.contains(&temp_tag_candidate));
        assert!(live_attached.contains(&unrelated_blob));

        drop(live_temp_tag);
        test.cleanup().await;
        Ok(())
    }

    #[tokio::test]
    async fn plan_clears_pending_when_all_candidates_are_referenced_or_absent() -> anyhow::Result<()>
    {
        let test = TestState::new().await?;
        let reclaim = BlobReclaim::new();

        // Case A: candidate is absent from the blob store (already swept).
        let unreferenced = test.add_unreferenced_blob(b"temporary-candidate").await?;
        stage(&test.state, "share-a", &[unreferenced]).await?;
        assert!(reclaim.plan(&test.state).await?.is_some()); // run 1 spent on share-a

        let absent_hash = Hash::new(b"never-stored-blob");
        test.state
            .mirror_state
            .clear_pending_reclaims("share-a")
            .await?;
        stage(&test.state, "share-a", &[absent_hash]).await?;
        assert!(reclaim.plan(&test.state).await?.is_none());
        assert!(
            test.state
                .mirror_state
                .list_pending_reclaims("share-a")
                .await?
                .is_empty()
        );
        // Prior run count was forgotten; re-staging unreferenced gets a full 3-run budget.
        stage(&test.state, "share-a", &[unreferenced]).await?;
        for _ in 1..=MAX_RUNS_PER_SHARE {
            assert!(reclaim.plan(&test.state).await?.is_some());
        }
        assert!(reclaim.plan(&test.state).await?.is_none());

        // Case B: candidate is present in store AND referenced by a doc.
        let doc = test.state.docs.create().await?;
        let author = test.state.docs.author_default().await?;
        let doc_hash = doc
            .set_bytes(
                author,
                b"file:still-used.bin".to_vec(),
                Bytes::from_static(b"still-used-content"),
            )
            .await?;

        // Spend 2 runs on share-b first, then switch candidate to `doc_hash` and verify forget.
        let deletable_b = test.add_unreferenced_blob(b"deletable-b").await?;
        stage(&test.state, "share-b", &[deletable_b]).await?;
        assert!(reclaim.plan(&test.state).await?.is_some());
        assert!(reclaim.plan(&test.state).await?.is_some());

        test.state
            .mirror_state
            .clear_pending_reclaims("share-b")
            .await?;
        stage(&test.state, "share-b", &[doc_hash]).await?;
        assert!(reclaim.plan(&test.state).await?.is_none());
        assert!(
            test.state
                .mirror_state
                .list_pending_reclaims("share-b")
                .await?
                .is_empty()
        );

        stage(&test.state, "share-b", &[deletable_b]).await?;
        for _ in 1..=MAX_RUNS_PER_SHARE {
            assert!(reclaim.plan(&test.state).await?.is_some());
        }

        test.cleanup().await;
        Ok(())
    }

    #[tokio::test]
    async fn plan_gives_up_after_max_runs_per_share_and_resets_budget() -> anyhow::Result<()> {
        let test = TestState::new().await?;
        let reclaim = BlobReclaim::new();
        let hash = test.add_unreferenced_blob(b"stuck-blob").await?;

        stage(&test.state, "share-stuck", &[hash]).await?;

        for run in 1..=MAX_RUNS_PER_SHARE {
            let protect = reclaim
                .plan(&test.state)
                .await?
                .unwrap_or_else(|| panic!("expected Some(protect) on run {run}"));
            assert!(!protect.contains(&hash));
            assert_eq!(
                test.state
                    .mirror_state
                    .list_pending_reclaims("share-stuck")
                    .await?,
                vec![hash.to_string()]
            );
        }

        // Run MAX_RUNS_PER_SHARE + 1 (4th run) gives up, clears pending, and forgets the budget.
        assert!(reclaim.plan(&test.state).await?.is_none());
        assert!(
            test.state
                .mirror_state
                .list_pending_reclaims("share-stuck")
                .await?
                .is_empty()
        );

        // Re-staging grants a fresh MAX_RUNS_PER_SHARE budget.
        stage(&test.state, "share-stuck", &[hash]).await?;
        let protect = reclaim
            .plan(&test.state)
            .await?
            .expect("expected fresh budget after giving up");
        assert!(!protect.contains(&hash));

        test.cleanup().await;
        Ok(())
    }

    #[tokio::test]
    async fn plan_processes_multiple_shares_independently_in_order() -> anyhow::Result<()> {
        let test = TestState::new().await?;
        let reclaim = BlobReclaim::new();

        let hash_a = test.add_unreferenced_blob(b"blob-share-a").await?;
        let hash_b = test.add_unreferenced_blob(b"blob-share-b").await?;

        stage(&test.state, "share-b", &[hash_b]).await?;
        stage(&test.state, "share-a", &[hash_a]).await?;

        // `ORDER BY share_id ASC` selects `share-a` first and keeps `hash_b` protected.
        for _ in 1..=MAX_RUNS_PER_SHARE {
            let protect = reclaim
                .plan(&test.state)
                .await?
                .expect("expected share-a plan");
            assert!(!protect.contains(&hash_a));
            assert!(
                protect.contains(&hash_b),
                "hash_b must stay protected while planning share-a"
            );
        }

        // Run 4 gives up on share-a and clears it.
        assert!(reclaim.plan(&test.state).await?.is_none());
        assert!(
            test.state
                .mirror_state
                .list_pending_reclaims("share-a")
                .await?
                .is_empty()
        );

        // Now share-b gets its full independent MAX_RUNS_PER_SHARE budget.
        for _ in 1..=MAX_RUNS_PER_SHARE {
            let protect = reclaim
                .plan(&test.state)
                .await?
                .expect("expected share-b plan");
            assert!(!protect.contains(&hash_b));
        }
        assert!(reclaim.plan(&test.state).await?.is_none());

        test.cleanup().await;
        Ok(())
    }

    #[tokio::test]
    async fn capture_space_hashes_and_stage_combine_doc_and_mirror_and_skip_empty()
    -> anyhow::Result<()> {
        let test = TestState::new().await?;

        // Invalid share_id fails.
        assert!(
            capture_space_hashes(&test.state, "not-a-space-id")
                .await
                .is_err()
        );

        // Valid SpaceId with no local doc fails.
        let missing_space = crate::domain::space::SpaceId::from_bytes([0x42; 32]).to_string();
        assert!(
            capture_space_hashes(&test.state, &missing_space)
                .await
                .is_err()
        );

        // Create a local doc with a content entry, plus mirror rows including `Hash::EMPTY`,
        // a duplicate hash, an extra mirror-only hash, and an unparsable hash.
        let doc = test.state.docs.create().await?;
        let author = test.state.docs.author_default().await?;
        let share_id = crate::doc_keys::space_id_from_namespace(doc.id()).to_string();

        let hash_a = doc
            .set_bytes(
                author,
                b"file:a.bin".to_vec(),
                Bytes::from_static(b"file-a-content"),
            )
            .await?;

        let hash_b = test.add_unreferenced_blob(b"mirror-only-content").await?;

        // Duplicate `hash_a`, add `hash_b`, `Hash::EMPTY`, and an unparsable 64-char hash in mirror_entries.
        let bad_hash = "z".repeat(64);
        test.state
            .mirror_state
            .upsert_entry(
                &share_id,
                "a.bin",
                PathKind::Mirrored,
                Some(&hash_a.to_string()),
                None,
            )
            .await?;
        test.state
            .mirror_state
            .upsert_entry(
                &share_id,
                "b.bin",
                PathKind::Freed,
                Some(&hash_b.to_string()),
                None,
            )
            .await?;
        test.state
            .mirror_state
            .upsert_entry(
                &share_id,
                "empty.bin",
                PathKind::Mirrored,
                Some(&Hash::EMPTY.to_string()),
                None,
            )
            .await?;
        test.state
            .mirror_state
            .upsert_entry(
                &share_id,
                "corrupt.bin",
                PathKind::Mirrored,
                Some(&bad_hash),
                None,
            )
            .await?;

        let captured = capture_space_hashes(&test.state, &share_id).await?;
        let mut expected = vec![hash_a, hash_b];
        expected.sort_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
        assert_eq!(captured, expected);

        stage(&test.state, &share_id, &captured).await?;
        let mut staged = test
            .state
            .mirror_state
            .list_pending_reclaims(&share_id)
            .await?;
        staged.sort();
        let mut expected_strings: Vec<String> = expected.iter().map(|h| h.to_string()).collect();
        expected_strings.sort();
        assert_eq!(staged, expected_strings);

        test.cleanup().await;
        Ok(())
    }
}
