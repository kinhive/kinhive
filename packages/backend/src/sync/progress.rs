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
    time::{MissedTickBehavior, interval},
};

/// Snapshot of a single share's sync progress at a point in time.
///
/// Exported via `GET /api/shareSyncProgress?shareId=<id>` for UI polling.
#[derive(Debug, Clone)]
pub struct SyncProgress {
    /// Share ID (namespace) being synced
    pub share_id: String,
    /// Current phase: `discovering-local-state`, `fetching-manifest`, `applying-plan`, `completed`, or `error`
    pub phase: String,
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
}

impl ReadSyncManager {
    pub fn new() -> Self {
        Self {
            tasks: Arc::new(Mutex::new(HashMap::new())),
            progress: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Update progress state for a share.
    ///
    /// Called from within the sync loop; propagates to HTTP API consumers.
    pub async fn set_progress(
        &self,
        share_id: &str,
        phase: &str,
        processed_items: u64,
        total_items: Option<u64>,
        message: String,
    ) {
        let mut progress = self.progress.lock().await;
        progress.insert(
            share_id.to_string(),
            SyncProgress {
                share_id: share_id.to_string(),
                phase: phase.to_string(),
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
                phase: "error".to_string(),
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
        if let Some(handle) = tasks.remove(&doc_id) {
            handle.abort();
        }
        tasks.insert(doc_id, tokio::spawn(task));
    }

    /// Abort all running sync tasks (called during graceful shutdown).
    pub async fn stop_all(&self) {
        let mut tasks = self.tasks.lock().await;
        for (_, task) in tasks.drain() {
            task.abort();
        }
    }

    /// Abort the sync task for a specific document, if running.
    ///
    /// Returns `true` if a task was found and aborted.
    pub async fn stop_doc(&self, doc_id: &NamespaceId) -> bool {
        let mut tasks = self.tasks.lock().await;
        if let Some(handle) = tasks.remove(doc_id) {
            handle.abort();
            true
        } else {
            false
        }
    }

    /// Factory method: return a throttle configured for sync progress updates (750ms min interval).
    ///
    /// Use this to limit progress API calls to at most once per 750ms,
    /// reducing UI update churn.
    pub fn progress_throttle() -> ProgressThrottle {
        ProgressThrottle::new(Duration::from_millis(750))
    }

    /// Factory method: return an interval ticker for the sync loop (3 seconds, delay-on-miss).
    ///
    /// Used by the background sync loop to call `sync_read_mirror_once()` periodically.
    pub fn sync_interval() -> tokio::time::Interval {
        let mut ticker = interval(Duration::from_secs(3));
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
