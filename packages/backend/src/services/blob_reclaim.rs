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
