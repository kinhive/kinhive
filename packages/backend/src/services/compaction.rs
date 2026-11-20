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

    // Idle: no recent events AND no recent API requests. A u64::MAX env
    // override saturates to i64::MAX instead of wrapping negative, which would
    // mark the node idle on every tick.
    let idle_threshold = cfg.compaction_idle_threshold_secs.min(i64::MAX as u64) as i64;
    let api_idle = (now - tracker.last_api_request()) >= idle_threshold;
    let event_idle = match last_event_age_secs(&state.ticket_store).await {
        Some(age) => age >= idle_threshold,
        None => true, // no events at all → idle since forever
    };
    if !(api_idle && event_idle) {
        return false;
    }

    let max_id = state
        .ticket_store
        .max_event_id()
        .await
        .ok()
        .flatten()
        .unwrap_or(0);
    compaction_due(
        cfg,
        now,
        tracker.last_compaction(),
        tracker.last_compacted_max_id(),
        max_id,
    )
}

/// Whether an idle node is due for a pass: enough time since the last one, or
/// enough new events since it.
///
/// `u64` config values saturate at `i64::MAX` for the comparison — an
/// operator-set `COMPACTION_INTERVAL_DAYS` beyond that must not overflow
/// `days * 86_400` (a panic that kills the loop task in debug builds, a wrap
/// making every tick due in release), and a threshold must not wrap negative
/// and force a pass on every tick.
fn compaction_due(
    cfg: &crate::config::AppConfig,
    now: i64,
    last_compaction: i64,
    last_compacted_max_id: i64,
    max_id: i64,
) -> bool {
    let interval_secs = cfg
        .compaction_interval_days
        .saturating_mul(86_400)
        .min(i64::MAX as u64) as i64;
    let time_eligible = last_compaction == 0 || (now - last_compaction) >= interval_secs;
    let new_events = max_id.saturating_sub(last_compacted_max_id);
    let event_eligible = new_events >= cfg.compaction_event_threshold.min(i64::MAX as u64) as i64;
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

    /// Extreme `COMPACTION_*` env overrides saturate instead of overflowing
    /// or wrapping negative.
    #[test]
    fn compaction_due_saturates_extreme_config() {
        let mut cfg = crate::config::AppConfig::default();
        let now = chrono::Utc::now().timestamp();

        // `days * 86_400` overflows u64 (panic in debug, wrap in release);
        // saturating keeps the node "not yet due" by time.
        cfg.compaction_interval_days = u64::MAX;
        assert!(!compaction_due(&cfg, now, now, 0, 0));

        // `threshold as i64` wraps u64::MAX to -1, making every event count
        // eligible; saturating keeps it not-due.
        cfg.compaction_interval_days = 1;
        cfg.compaction_event_threshold = u64::MAX;
        assert!(!compaction_due(&cfg, now, now, 0, 1));

        // Ordinary triggers still work: enough events, or enough time.
        cfg.compaction_event_threshold = 1;
        assert!(compaction_due(&cfg, now, now, 0, 1));
        cfg.compaction_event_threshold = u64::MAX;
        cfg.compaction_interval_days = 7;
        assert!(compaction_due(&cfg, now, now - 8 * 86_400, 0, 0));
        // Never compacted before → always due.
        assert!(compaction_due(&cfg, now, 0, 0, 0));
    }
}
