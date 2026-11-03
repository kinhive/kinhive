//! Event-stream compaction (Story 23).
//!
//! Terminal-state detection and the DELETE queries live in
//! [`crate::store::event_store`]; this module owns the orchestration, the
//! idle-detector state, and the background loop that triggers automatic
//! compaction when the system is idle and due.

use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use crate::AppState;
use crate::store::event_store::CompactionStats;
use crate::store::ticket_store::SqliteTicketStore;

/// Shared idle-detection state.
///
/// `last_api_request` is bumped by HTTP middleware on every request;
/// `last_compaction` / `last_compacted_max_id` are updated after each pass.
pub struct IdleTracker {
    last_api_request: AtomicI64,
    last_compaction: AtomicI64,
    last_compacted_max_id: AtomicI64,
}

impl IdleTracker {
    pub fn new() -> Self {
        Self {
            last_api_request: AtomicI64::new(0),
            last_compaction: AtomicI64::new(0),
            last_compacted_max_id: AtomicI64::new(0),
        }
    }

    /// Record an HTTP request (called from axum middleware).
    pub fn touch_api(&self) {
        self.last_api_request
            .store(chrono::Utc::now().timestamp(), Ordering::Relaxed);
    }

    fn last_api_request(&self) -> i64 {
        self.last_api_request.load(Ordering::Relaxed)
    }

    fn last_compaction(&self) -> i64 {
        self.last_compaction.load(Ordering::Relaxed)
    }

    fn last_compacted_max_id(&self) -> i64 {
        self.last_compacted_max_id.load(Ordering::Relaxed)
    }

    fn mark_compacted(&self, max_event_id: i64) {
        self.last_compaction
            .store(chrono::Utc::now().timestamp(), Ordering::Relaxed);
        self.last_compacted_max_id
            .store(max_event_id, Ordering::Relaxed);
    }
}

impl Default for IdleTracker {
    fn default() -> Self {
        Self::new()
    }
}

/// Run one compaction pass against the event store.
pub async fn run_compaction(
    store: &SqliteTicketStore,
    retention_days: i64,
) -> anyhow::Result<CompactionStats> {
    store.compact_streams(retention_days).await
}

/// Age (seconds) of the most recent event; `None` when there are no events.
async fn last_event_age_secs(store: &SqliteTicketStore) -> Option<i64> {
    let latest = store.latest_event_created_at().await.ok().flatten()?;
    let ts = chrono::DateTime::parse_from_rfc3339(&latest)
        .ok()?
        .timestamp();
    Some(chrono::Utc::now().timestamp().saturating_sub(ts))
}

/// Decide whether automatic compaction should run now.
async fn should_compact(state: &AppState) -> bool {
    let cfg = &state.config;
    let now = chrono::Utc::now().timestamp();
    let tracker = &state.compaction_tracker;

    // Idle: no recent events AND no recent API requests.
    let idle_threshold = cfg.compaction_idle_threshold_secs as i64;
    let api_idle = (now - tracker.last_api_request()) >= idle_threshold;
    let event_idle = match last_event_age_secs(&state.ticket_store).await {
        Some(age) => age >= idle_threshold,
        None => true, // no events at all → idle since forever
    };
    if !(api_idle && event_idle) {
        return false;
    }

    // Time or event-count threshold.
    let last = tracker.last_compaction();
    let time_eligible = last == 0 || (now - last) >= (cfg.compaction_interval_days * 86_400) as i64;
    let max_id = state
        .ticket_store
        .max_event_id()
        .await
        .ok()
        .flatten()
        .unwrap_or(0);
    let new_events = max_id.saturating_sub(tracker.last_compacted_max_id());
    let event_eligible = new_events >= cfg.compaction_event_threshold as i64;

    time_eligible || event_eligible
}

/// Spawn the background idle-compaction loop. Returns a handle for shutdown.
pub fn start_compaction_loop(state: Arc<AppState>) -> tokio::task::JoinHandle<()> {
    let tick_secs = state.config.compaction_idle_threshold_secs.max(1);
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(tick_secs));
        // Skip the immediate first tick so we never compact at startup.
        interval.tick().await;
        loop {
            interval.tick().await;
            if !should_compact(&state).await {
                continue;
            }
            match run_compaction(
                &state.ticket_store,
                state.config.event_stream_retention_days,
            )
            .await
            {
                Ok(stats) => {
                    if let Ok(Some(max_id)) = state.ticket_store.max_event_id().await {
                        state.compaction_tracker.mark_compacted(max_id);
                    }
                    tracing::info!(
                        streams_compacted = stats.streams_compacted,
                        streams_folded = stats.streams_folded,
                        events_deleted = stats.events_deleted,
                        "idle compaction complete"
                    );
                }
                Err(err) => {
                    tracing::warn!(error = %err, "idle compaction failed");
                }
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_tracker_starts_empty() {
        let t = IdleTracker::new();
        assert_eq!(t.last_api_request(), 0);
        assert_eq!(t.last_compaction(), 0);
        assert_eq!(t.last_compacted_max_id(), 0);
    }

    #[test]
    fn idle_tracker_touch_and_mark() {
        let t = IdleTracker::new();
        t.touch_api();
        assert!(t.last_api_request() > 0);
        t.mark_compacted(42);
        assert!(t.last_compaction() > 0);
        assert_eq!(t.last_compacted_max_id(), 42);
    }
}
