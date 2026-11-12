//! Progress tracking and task lifecycle for read-only mirror synchronization.
//!
//! Provides:
//! - `SyncProgress`: Per-share sync state snapshots exported to HTTP API
//! - `ReadSyncManager`: Manage background sync tasks (spawn, abort, query)
//! - `ProgressThrottle`: Rate-limit progress update emissions to UI

use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};

use iroh_docs::NamespaceId;
use tokio::{
    sync::Mutex,
    task::JoinHandle,
    time::{MissedTickBehavior, interval, timeout},
};

use crate::api_types::SyncPhase;

/// Snapshot of a single share's sync progress at a point in time.
///
/// Exported via `GET /api/shareSyncProgress?shareId=<id>` for UI polling.
#[derive(Debug, Clone)]
pub struct SyncProgress {
    /// Share ID (namespace) being synced
    pub share_id: String,
    /// Current phase of the sync lifecycle
    pub phase: SyncPhase,
    /// Number of items processed so far (e.g., files written)
    pub processed_items: u64,
    /// Total items to process (if known), or `None` during discovery
    pub total_items: Option<u64>,
    /// Timestamp when this progress was last updated
    pub updated_at: std::time::SystemTime,
    /// Human-readable status message
    pub message: String,
    /// If true, this sync encountered a fatal error and stopped
    pub is_error: bool,
}

/// Manages the lifecycle of per-share read-only sync background tasks.
///
/// Spawns one Tokio task per document, which runs an infinite loop calling
/// `sync_read_mirror_once()` every 3 seconds.
#[derive(Debug)]
pub struct ReadSyncManager {
    /// Keyed by doc NamespaceId: running sync task handles
    tasks: Arc<Mutex<HashMap<NamespaceId, JoinHandle<()>>>>,
    /// Keyed by share ID (namespace as string): latest progress snapshots
    progress: Arc<Mutex<HashMap<String, SyncProgress>>>,
    /// Keyed by share ID: throttle state for event-log progress emission.
    event_progress: Arc<Mutex<HashMap<String, SyncEventProgressThrottle>>>,
}

impl ReadSyncManager {
    pub fn new() -> Self {
        Self {
            tasks: Arc::new(Mutex::new(HashMap::new())),
            progress: Arc::new(Mutex::new(HashMap::new())),
            event_progress: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Update progress state for a share.
    ///
    /// Called from within the sync loop; propagates to HTTP API consumers.
    pub async fn set_progress(
        &self,
        share_id: &str,
        phase: SyncPhase,
        processed_items: u64,
        total_items: Option<u64>,
        message: String,
    ) {
        let mut progress = self.progress.lock().await;
        progress.insert(
            share_id.to_string(),
            SyncProgress {
                share_id: share_id.to_string(),
                phase,
                processed_items,
                total_items,
                updated_at: std::time::SystemTime::now(),
                message,
                is_error: false,
            },
        );
    }

    /// Update progress for a share unless the last cycle failed.
    ///
    /// The sync loop retries every interval, so a failed cycle would otherwise
    /// be overwritten by the next cycle's first phase before anyone sampled it:
    /// the share reads as `applying-plan` with no progress forever. A failure
    /// stays visible until a cycle gets far enough to report real progress —
    /// [`Self::set_progress`] from the per-file loop or [`Self::set_error`]
    /// again — which is what a successful retry does.
    pub async fn set_progress_unless_error(
        &self,
        share_id: &str,
        phase: SyncPhase,
        processed_items: u64,
        total_items: Option<u64>,
        message: String,
    ) {
        let mut progress = self.progress.lock().await;
        if progress
            .get(share_id)
            .is_some_and(|current| current.is_error)
        {
            return;
        }
        progress.insert(
            share_id.to_string(),
            SyncProgress {
                share_id: share_id.to_string(),
                phase,
                processed_items,
                total_items,
                updated_at: std::time::SystemTime::now(),
                message,
                is_error: false,
            },
        );
    }

    /// Mark a share's sync as failed with the given error message.
    pub async fn set_error(&self, share_id: &str, message: String) {
        let mut progress = self.progress.lock().await;
        progress.insert(
            share_id.to_string(),
            SyncProgress {
                share_id: share_id.to_string(),
                phase: SyncPhase::Error,
                processed_items: 0,
                total_items: None,
                updated_at: std::time::SystemTime::now(),
                message,
                is_error: true,
            },
        );
    }

    /// Retrieve the latest progress snapshot for a share (if any).
    pub async fn get_progress(&self, share_id: &str) -> Option<SyncProgress> {
        self.progress.lock().await.get(share_id).cloned()
    }

    /// Per-share state entries currently held: `(progress, event_progress)`.
    ///
    /// Both maps are keyed by share id and pruned when the share's sync stops,
    /// so their size is the number of shares this process is syncing now.
    pub async fn tracked_share_state(&self) -> (usize, usize) {
        let progress = self.progress.lock().await.len();
        let event_progress = self.event_progress.lock().await.len();
        (progress, event_progress)
    }

    /// Whether a read-sync task is currently running for this document.
    pub async fn is_running(&self, doc_id: &NamespaceId) -> bool {
        self.tasks.lock().await.contains_key(doc_id)
    }

    /// Check whether a read-sync progress domain event should be emitted.
    pub async fn should_emit_progress_event(
        &self,
        share_id: &str,
        processed_items: u64,
        total_items: Option<u64>,
    ) -> bool {
        self.should_emit_progress_event_at(share_id, processed_items, total_items, Instant::now())
            .await
    }

    async fn should_emit_progress_event_at(
        &self,
        share_id: &str,
        processed_items: u64,
        total_items: Option<u64>,
        now: Instant,
    ) -> bool {
        let Some(total_items) = total_items.filter(|total| *total > 0) else {
            return false;
        };

        let mut throttles = self.event_progress.lock().await;
        let throttle = throttles.entry(share_id.to_string()).or_default();
        throttle.should_emit_at(now, processed_items, total_items)
    }

    /// Spawn a new background sync task for `doc_id`, aborting any existing task.
    ///
    /// The caller provides the async task (e.g., a loop calling `sync_read_mirror_once()`
    /// on a 3-second interval).
    pub async fn start_or_replace(
        &self,
        doc_id: NamespaceId,
        task: impl std::future::Future<Output = ()> + Send + 'static,
    ) {
        let mut tasks = self.tasks.lock().await;
        let previous = tasks.remove(&doc_id);
        if let Some(handle) = &previous {
            handle.abort();
        }
        // abort() is cooperative: the replacement waits for the predecessor to
        // finish unwinding, so two sync loops never write the same mirror.
        tasks.insert(
            doc_id,
            tokio::spawn(async move {
                if let Some(handle) = previous {
                    let _ = handle.await;
                }
                task.await;
            }),
        );
    }

    /// Abort all running sync tasks and drop every per-share snapshot
    /// (called during graceful shutdown).
    pub async fn stop_all(&self) {
        let drained: Vec<JoinHandle<()>> = {
            let mut tasks = self.tasks.lock().await;
            tasks.drain().map(|(_, task)| task).collect()
        };
        for task in &drained {
            task.abort();
        }
        for task in drained {
            if timeout(Duration::from_secs(5), task).await.is_err() {
                tracing::warn!("read sync task did not stop within 5s of abort");
            }
        }
        self.progress.lock().await.clear();
        self.event_progress.lock().await.clear();
    }

    /// Abort the sync task for a specific document, if running, and drop its
    /// per-share snapshots.
    ///
    /// The snapshots are removed whether or not a task was running: a
    /// read-only source root publishes a static `Completed` snapshot without
    /// ever spawning a task, and removing the share must clear it too.
    ///
    /// The aborted task is awaited before the snapshots are dropped, because
    /// `abort` is cooperative: a task in the middle of a cycle reaches its next
    /// await point only after finishing the current poll, and that poll can
    /// still write a snapshot.
    ///
    /// Returns `true` if a task was found and aborted.
    pub async fn stop_doc(&self, doc_id: &NamespaceId) -> bool {
        let handle = {
            let mut tasks = self.tasks.lock().await;
            tasks.remove(doc_id)
        };
        let stopped = handle.is_some();
        if let Some(handle) = handle {
            handle.abort();
            if timeout(Duration::from_secs(5), handle).await.is_err() {
                tracing::warn!("read sync task did not stop within 5s of abort");
            }
        }
        self.clear_share_state(doc_id).await;
        stopped
    }

    /// Drop the progress and event-throttle entries for a share.
    async fn clear_share_state(&self, doc_id: &NamespaceId) {
        let share_id = doc_id.to_string();
        self.progress.lock().await.remove(&share_id);
        self.event_progress.lock().await.remove(&share_id);
    }

    /// Factory method: return a throttle configured for sync progress updates.
    ///
    /// Use this to limit progress API calls to at most once per the configured
    /// interval, reducing UI update churn.
    pub fn progress_throttle(interval: Duration) -> ProgressThrottle {
        ProgressThrottle::new(interval)
    }

    /// Factory method: return an interval ticker for the sync loop (delay-on-miss).
    ///
    /// Used by the background sync loop to call `sync_read_mirror_once()` periodically.
    pub fn sync_interval(period: Duration) -> tokio::time::Interval {
        let mut ticker = interval(period);
        ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);
        ticker
    }
}

impl Default for ReadSyncManager {
    fn default() -> Self {
        Self::new()
    }
}

/// Rate-limiting gate for progress updates.
///
/// Ensures progress notifications are emitted at most once per `min_interval`.
/// Prevents flooding the HTTP API or database with redundant updates.
pub struct ProgressThrottle {
    min_interval: Duration,
    last_emit: Instant,
}

impl ProgressThrottle {
    pub fn new(min_interval: Duration) -> Self {
        Self {
            min_interval,
            last_emit: Instant::now() - min_interval,
        }
    }

    /// Check if enough time has passed since the last emit.
    /// If yes, update `last_emit` and return true; otherwise return false.
    pub fn should_emit(&mut self) -> bool {
        if self.last_emit.elapsed() >= self.min_interval {
            self.last_emit = Instant::now();
            true
        } else {
            false
        }
    }
}

const SYNC_PROGRESS_EVENT_RATIO_STEP: f64 = 0.0005;
const SYNC_PROGRESS_EVENT_MIN_INTERVAL: Duration = Duration::from_secs(1);

#[derive(Debug)]
struct SyncEventProgressThrottle {
    last_seen_ratio: f64,
    last_emitted_bucket: u64,
    last_emit_at: Option<Instant>,
}

impl Default for SyncEventProgressThrottle {
    fn default() -> Self {
        Self {
            last_seen_ratio: 0.0,
            last_emitted_bucket: 0,
            last_emit_at: None,
        }
    }
}

impl SyncEventProgressThrottle {
    fn should_emit_at(&mut self, now: Instant, processed_items: u64, total_items: u64) -> bool {
        if total_items == 0 {
            return false;
        }

        let ratio = (processed_items as f64 / total_items as f64).clamp(0.0, 1.0);
        let current_bucket = (ratio / SYNC_PROGRESS_EVENT_RATIO_STEP).floor() as u64;

        if ratio < self.last_seen_ratio {
            self.last_emitted_bucket = 0;
        }

        let cooldown_elapsed = self.last_emit_at.is_none_or(|last_emit_at| {
            now.saturating_duration_since(last_emit_at) >= SYNC_PROGRESS_EVENT_MIN_INTERVAL
        });

        let should_emit =
            current_bucket > 0 && current_bucket > self.last_emitted_bucket && cooldown_elapsed;

        self.last_seen_ratio = ratio;

        if should_emit {
            self.last_emitted_bucket = current_bucket;
            self.last_emit_at = Some(now);
        }

        should_emit
    }
}

#[cfg(test)]
mod tests {
    use super::{ReadSyncManager, SyncEventProgressThrottle};
    use std::time::{Duration, Instant};

    #[test]
    fn sync_event_throttle_emits_on_first_threshold_crossing() {
        let base = Instant::now();
        let mut throttle = SyncEventProgressThrottle::default();

        assert!(!throttle.should_emit_at(base, 0, 2_000));
        assert!(throttle.should_emit_at(base, 1, 1_000));
    }

    #[test]
    fn sync_event_throttle_respects_one_second_cooldown() {
        let base = Instant::now();
        let mut throttle = SyncEventProgressThrottle::default();

        assert!(throttle.should_emit_at(base, 1, 1_000));
        assert!(!throttle.should_emit_at(base + Duration::from_millis(999), 2, 1_000));
        assert!(throttle.should_emit_at(base + Duration::from_secs(1), 2, 1_000));
    }

    #[test]
    fn sync_event_throttle_resets_when_progress_cycle_restarts() {
        let base = Instant::now();
        let mut throttle = SyncEventProgressThrottle::default();

        assert!(throttle.should_emit_at(base, 8, 10));
        assert!(!throttle.should_emit_at(base + Duration::from_millis(100), 1, 10));
        assert!(throttle.should_emit_at(base + Duration::from_secs(2), 1, 10));
    }

    #[tokio::test]
    async fn read_sync_manager_skips_missing_or_zero_totals() {
        let manager = ReadSyncManager::new();

        assert!(!manager.should_emit_progress_event("share-1", 1, None).await);
        assert!(
            !manager
                .should_emit_progress_event("share-1", 1, Some(0))
                .await
        );
    }

    fn doc_id(seed: u8) -> iroh_docs::NamespaceId {
        iroh_docs::NamespaceSecret::from_bytes(&[seed; 32])
            .public_key()
            .into()
    }

    /// A read-only source root publishes a static `Completed` snapshot without
    /// ever spawning a sync task, so stopping it has no handle to abort and
    /// must still release the snapshot.
    #[tokio::test]
    async fn stop_doc_releases_snapshots_of_a_share_without_a_task() {
        let manager = ReadSyncManager::new();
        let doc_id = doc_id(7);
        let share_id = doc_id.to_string();

        manager
            .set_progress(
                &share_id,
                crate::api_types::SyncPhase::Completed,
                0,
                None,
                "publishing local changes only".to_string(),
            )
            .await;
        assert!(
            manager
                .should_emit_progress_event(&share_id, 1, Some(2))
                .await
        );
        assert_eq!(manager.tracked_share_state().await, (1, 1));

        assert!(
            !manager.stop_doc(&doc_id).await,
            "no task was running for a publishing-only share"
        );
        assert_eq!(manager.tracked_share_state().await, (0, 0));
        assert!(manager.get_progress(&share_id).await.is_none());
    }

    #[tokio::test]
    async fn stop_all_releases_every_share_snapshot() {
        let manager = ReadSyncManager::new();
        let doc_ids: Vec<iroh_docs::NamespaceId> = (1..=3).map(doc_id).collect();

        for doc_id in &doc_ids {
            let share_id = doc_id.to_string();
            manager
                .start_or_replace(*doc_id, std::future::pending::<()>())
                .await;
            manager
                .set_progress(
                    &share_id,
                    crate::api_types::SyncPhase::ApplyingPlan,
                    1,
                    Some(2),
                    "applying".to_string(),
                )
                .await;
            assert!(
                manager
                    .should_emit_progress_event(&share_id, 1, Some(2))
                    .await
            );
        }
        assert_eq!(manager.tracked_share_state().await, (3, 3));

        manager.stop_all().await;

        assert_eq!(manager.tracked_share_state().await, (0, 0));
        for doc_id in &doc_ids {
            assert!(!manager.is_running(doc_id).await);
        }
    }
}
