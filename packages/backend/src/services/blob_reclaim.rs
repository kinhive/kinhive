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
//! ## Stalls
//!
//! Upstream's collector exits after one failed run (`iroh-blobs#291`), and a
//! staged plan is then never executed: the bytes stay, disk grows, and nothing
//! in the process says so. The reclaimer therefore keeps the timestamp of the
//! last completed run and reads the age of the oldest staged plan from
//! `pending_blob_reclaims`, and [`BlobReclaim::check_stall`] reports a plan that
//! outlived its threshold as one activity event. The check runs on its own tick
//! because a stopped collector never calls the protect callback it would have to
//! be detected from.
//!
//! Detection only: reporting a stall changes nothing about what a sweep does.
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
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use chrono::{DateTime, SecondsFormat, Utc};
use futures_util::StreamExt;
use iroh_blobs::api::proto::BlobStatus;
use iroh_blobs::store::{GcConfig, ProtectCb, ProtectOutcome};
use iroh_blobs::{Hash, HashAndFormat};
use iroh_docs::store::Query;
use serde::Serialize;

use crate::AppState;
use crate::activity::ActivityEventKind;

/// Interval of the garbage collector that runs staged reclamations.
///
/// A removal reaches the store through the collector, so this bounds reclamation
/// latency: one run sweeps, the next one confirms and clears the plan.
pub const SWEEP_INTERVAL: Duration = Duration::from_secs(2);

/// A candidate that survives this many runs is held by something a sweep cannot
/// remove; the reclamation gives up rather than sweep forever.
const MAX_RUNS_PER_SHARE: u32 = 3;

/// Age a staged plan may reach before it is reported as stalled.
///
/// The threshold is expressed in collector intervals (`BLOB_RECLAIM_STALL_INTERVALS`),
/// so it follows the sweep cadence instead of repeating it.
pub fn stall_threshold(intervals: u32) -> Duration {
    SWEEP_INTERVAL * intervals.max(1)
}

/// The reclaimer's bookkeeping, as the diagnostics bundle reports it.
///
/// Every age is measured at collection time. A `None` age means the fact is not
/// observable: no run has completed yet, or nothing is staged.
#[derive(Serialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct BlobReclaimStatus {
    /// When the collector last completed a run, as RFC 3339 UTC.
    pub last_completed_run_at: Option<String>,
    /// Seconds between that run and the collection.
    pub last_completed_run_age_seconds: Option<u64>,
    /// Age of the oldest staged plan.
    pub oldest_staged_plan_age_seconds: Option<u64>,
    /// The collector interval both ages are scaled against.
    pub sweep_interval_seconds: u64,
    /// A staged plan older than this is reported as stalled.
    pub stall_threshold_seconds: u64,
}

/// Turns staged removal candidates into garbage-collector live sets.
pub struct BlobReclaim {
    /// Set once the application state exists; the collector callback runs on the
    /// blob store's own runtime from the moment the store is loaded.
    state: Mutex<Option<Weak<AppState>>>,
    /// Runs already spent on a share, so a stuck candidate cannot loop.
    runs: Mutex<HashMap<String, u32>>,
    /// When the collector last completed a run, whatever its outcome. A
    /// collector that stopped never updates it, which is what makes the stop
    /// visible.
    last_run: Mutex<Option<SystemTime>>,
    /// Shares already reported as stalled for their current staged plan.
    reported: Mutex<HashSet<String>>,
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
            last_run: Mutex::new(None),
            reported: Mutex::new(HashSet::new()),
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
    /// Every invocation — including one that aborts — completes a run, so the
    /// timestamp is recorded here rather than inside a plan.
    async fn protect(self: &Arc<Self>, live: &mut HashSet<Hash>) -> ProtectOutcome {
        let outcome = self.protect_plan(live).await;
        self.record_completed_run();
        outcome
    }

    /// The plan half of one run.
    ///
    /// The enumeration runs as its own task: the collector requires the
    /// callback's future to be `Sync`, and no iroh future is.
    async fn protect_plan(self: &Arc<Self>, live: &mut HashSet<Hash>) -> ProtectOutcome {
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
            self.forget(&share_id);
            return Ok(None);
        }

        // Hashes anything living still points at: surviving documents, the
        // store's own tags (an in-flight transfer holds a temporary one) and
        // the owned v2 Space live sets (manifest content references; a
        // non-serving holder protects nothing once its write is verified).
        let mut referenced = document_hashes(state).await?;
        referenced.extend(tag_hashes(state).await?);
        referenced.extend(state.space_v2.live_content_hashes());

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
        // The plan this share was reported for is gone; a later plan reports
        // again.
        if let Ok(mut reported) = self.reported.lock() {
            reported.remove(share_id);
        }
    }

    /// Records one completed collector run.
    fn record_completed_run(&self) {
        if let Ok(mut slot) = self.last_run.lock() {
            *slot = Some(SystemTime::now());
        }
    }

    fn last_run(&self) -> Option<SystemTime> {
        self.last_run.lock().ok().and_then(|slot| *slot)
    }

    /// The bookkeeping the diagnostics bundle reports.
    ///
    /// `now` is the collection clock, so the ages and the bundle's own
    /// `collectedAt` agree.
    pub async fn status(&self, state: &AppState, now: SystemTime) -> BlobReclaimStatus {
        let last_run = self.last_run();
        let oldest = self.oldest_staged_plan(state).await;
        BlobReclaimStatus {
            last_completed_run_at: last_run
                .map(|at| DateTime::<Utc>::from(at).to_rfc3339_opts(SecondsFormat::Secs, true)),
            last_completed_run_age_seconds: last_run.map(|at| age_since(at, now).as_secs()),
            oldest_staged_plan_age_seconds: oldest.map(|at| age_since(at, now).as_secs()),
            sweep_interval_seconds: SWEEP_INTERVAL.as_secs(),
            stall_threshold_seconds: stall_threshold(state.config.blob_reclaim_stall_intervals)
                .as_secs(),
        }
    }

    /// Age of the oldest staged plan, or `None` when nothing is staged.
    async fn oldest_staged_plan(&self, state: &AppState) -> Option<SystemTime> {
        match state.mirror_state.pending_reclaim_staged_at().await {
            Ok(plans) => plans
                .iter()
                .filter_map(|(_, raw)| parse_staged_at(raw))
                .min(),
            Err(err) => {
                tracing::warn!(error = %err, "blob reclamation: staged plan age unavailable");
                None
            }
        }
    }

    /// Reports every staged plan that outlived the stall threshold, once each.
    ///
    /// `now` is the check's clock rather than a read inside the logic, so a test
    /// pins both edges without sleeping. A plan is remembered once reported and
    /// forgotten when it is cleared, so a new plan reports again. Returns the
    /// shares this call reported.
    pub async fn check_stall(&self, state: &AppState, now: SystemTime) -> Vec<String> {
        let threshold = stall_threshold(state.config.blob_reclaim_stall_intervals);
        let plans = match state.mirror_state.pending_reclaim_staged_at().await {
            Ok(plans) => plans,
            Err(err) => {
                tracing::warn!(error = %err, "blob reclamation: stall check skipped");
                return Vec::new();
            }
        };
        let staged: Vec<(String, SystemTime)> = plans
            .into_iter()
            .filter_map(|(share_id, raw)| Some((share_id, parse_staged_at(&raw)?)))
            .collect();
        // A plan that is gone is forgotten, so its share can report a new one.
        let live: HashSet<&str> = staged
            .iter()
            .map(|(share_id, _)| share_id.as_str())
            .collect();
        if let Ok(mut reported) = self.reported.lock() {
            reported.retain(|share_id| live.contains(share_id.as_str()));
        }

        let mut reported_now = Vec::new();
        for (share_id, staged_at) in staged {
            let age = age_since(staged_at, now);
            if age < threshold || !self.mark_reported(&share_id) {
                continue;
            }
            tracing::warn!(
                share_id = %share_id,
                age_secs = age.as_secs(),
                threshold_secs = threshold.as_secs(),
                "blob reclamation: staged plan outlived the stall threshold"
            );
            state
                .record_activity(
                    ActivityEventKind::BlobReclaimStalled,
                    format!(
                        "Blob reclamation for a removed space has waited {}s for a completed sweep (stall threshold {}s)",
                        age.as_secs(),
                        threshold.as_secs()
                    ),
                    Some(share_id.clone()),
                    None,
                    None,
                )
                .await;
            reported_now.push(share_id);
        }
        reported_now
    }

    /// Marks a share as reported for its current plan; `false` when it already
    /// was.
    fn mark_reported(&self, share_id: &str) -> bool {
        self.reported
            .lock()
            .map(|mut reported| reported.insert(share_id.to_owned()))
            .unwrap_or(false)
    }
}

/// Age of a timestamp measured against the check's clock; a clock that runs
/// backwards reads as zero rather than panicking.
fn age_since(stamp: SystemTime, now: SystemTime) -> Duration {
    now.duration_since(stamp).unwrap_or_default()
}

/// Parses the timestamp SQLite's `CURRENT_TIMESTAMP` writes into
/// `pending_blob_reclaims.staged_at`: UTC, second resolution.
fn parse_staged_at(raw: &str) -> Option<SystemTime> {
    let naive = chrono::NaiveDateTime::parse_from_str(raw, "%Y-%m-%d %H:%M:%S").ok()?;
    let seconds = u64::try_from(naive.and_utc().timestamp()).ok()?;
    UNIX_EPOCH.checked_add(Duration::from_secs(seconds))
}

/// Spawn the stall monitor for the blob reclaimer.
///
/// The collector's protect callback cannot report its own absence: upstream's
/// loop exits after one failed run (`iroh-blobs#291`), so a stall is exactly the
/// case where nothing calls back. The monitor ticks at the collector's own
/// interval and reads the staged plans from the store.
pub fn start_stall_monitor(state: Arc<AppState>) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(SWEEP_INTERVAL);
        // The first tick fires immediately; no run has completed at startup.
        ticker.tick().await;
        loop {
            ticker.tick().await;
            state
                .blob_reclaim
                .check_stall(&state, SystemTime::now())
                .await;
        }
    })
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
    use super::*;

    /// A run is recorded by the callback that completes it, whether or not it
    /// swept anything: this is the timestamp a stopped collector never updates.
    #[test]
    fn a_completed_run_records_its_timestamp() {
        let reclaim = BlobReclaim::new();
        assert!(reclaim.last_run().is_none());

        reclaim.record_completed_run();

        let at = reclaim.last_run().expect("run recorded");
        assert!(
            age_since(at, SystemTime::now()) < Duration::from_secs(1),
            "the recorded run must be the one just completed"
        );
    }

    /// `staged_at` is written by SQLite's `CURRENT_TIMESTAMP`, which is UTC at
    /// second resolution.
    #[test]
    fn the_staged_timestamp_is_parsed_as_utc_seconds() {
        assert_eq!(
            parse_staged_at("2026-12-03 01:02:03"),
            Some(UNIX_EPOCH + Duration::from_secs(1_796_259_723))
        );
        assert_eq!(parse_staged_at("not-a-timestamp"), None);
    }

    /// A clock that runs backwards reads as zero age rather than panicking.
    #[test]
    fn an_age_is_never_negative() {
        let now = UNIX_EPOCH + Duration::from_secs(10);
        assert_eq!(age_since(now, now), Duration::ZERO);
        assert_eq!(
            age_since(now + Duration::from_secs(5), now),
            Duration::ZERO,
            "a stamp in the future reads as no age"
        );
    }

    /// The threshold follows the sweep cadence and never collapses to zero.
    #[test]
    fn the_stall_threshold_is_counted_in_sweeps() {
        assert_eq!(stall_threshold(15), SWEEP_INTERVAL * 15);
        assert_eq!(stall_threshold(0), SWEEP_INTERVAL);
    }
}
