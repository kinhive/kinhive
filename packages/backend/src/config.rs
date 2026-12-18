//! Central runtime configuration for operationally-relevant tuning parameters.
//!
//! All settings have hardcoded defaults that can be overridden via environment
//! variables.  See [`AppConfig::from_env`] for the full list.
//!
//! Invalid values silently fall back to defaults (`parse().ok()`), matching the
//! established [`WatcherRuntimeConfig`](crate::fs::watcher_config::WatcherRuntimeConfig) pattern.

use std::env;
use std::time::Duration;

/// Parse an environment variable into a typed value, returning `None` on
/// missing or invalid input.
fn env_parse<T: std::str::FromStr>(key: &str) -> Option<T> {
    env::var(key).ok()?.parse::<T>().ok()
}

/// Warn once at startup when an env override exceeds the range its downstream
/// arithmetic can represent, so the operator sees the saturation instead of a
/// silent clamp.
fn warn_unrepresentable(key: &str, value: u64, limit: u64) {
    if value > limit {
        tracing::warn!(
            key,
            value,
            limit,
            "env override exceeds representable range and saturates"
        );
    }
}

/// Runtime configuration loaded from environment variables at startup.
///
/// ## Environment Variables
///
/// | Variable | Default | Unit | Description |
/// |---|---|---|---|
/// | `SYNC_LOOP_INTERVAL_SECS` | 3 | seconds | Main sync loop polling interval |
/// | `SYNC_PROGRESS_THROTTLE_MS` | 750 | milliseconds | Min interval between progress SSE updates |
/// | `AUTH_ENFORCEMENT_INTERVAL_SECS` | 10 | seconds | Periodic entitlement expiry check interval |
/// | `SHARE_IMPORT_TIMEOUT_SECS` | 10 | seconds | Timeout for iroh-docs document import |
/// | `SHARE_MANIFEST_TIMEOUT_SECS` | 2 | seconds | Timeout per manifest fetch attempt |
/// | `SHARE_MANIFEST_MAX_ATTEMPTS` | 50 | count | Max manifest fetch retry attempts |
/// | `STORE_MAX_ACTIVITY_EVENTS` | 200 | count | Max in-memory activity events |
/// | `STORE_SNAPSHOT_THRESHOLD` | 100 | count | Events before projection snapshot |
/// | `MIRROR_CURSOR_BATCH_SIZE` | 2048 | count | Mirror cursor page size |
/// | `MAX_CONCURRENT_DOWNLOADS` | 3 | count | Max concurrent provider download attempts |
/// | `PROVIDER_CONNECT_TIMEOUT_MS` | 30000 | milliseconds | Time allowed to connect to one blob provider before failing over |
/// | `CONTENT_FETCH_TIMEOUT_SECS` | 600 | seconds | Upper bound on one blob fetch across all its providers |
/// | `APPLY_BATCH_BYTE_BUDGET_MIB` | 256 | MiB | Max staged content one apply batch holds |
/// | `PROVIDER_FAILURE_THRESHOLD` | 3 | count | Consecutive provider failures before it is parked |
/// | `EVENT_STREAM_RETENTION_DAYS` | 90 | days | Min age before events are eligible for compaction |
/// | `COMPACTION_IDLE_THRESHOLD_SECS` | 120 | seconds | Seconds of silence before the node counts as idle for compaction |
/// | `COMPACTION_INTERVAL_DAYS` | 30 | days | Min days between automatic compactions |
/// | `COMPACTION_EVENT_THRESHOLD` | 5000 | count | New events since the last compaction that force an early pass |
/// | `INVITE_LINK_RETENTION_DAYS` | 30 | days | Retention of an expired pending invite link, measured from its redeem deadline |
/// | `INVITE_RETENTION_SWEEP_INTERVAL_SECS` | 3600 | seconds | Interval between expired invite-link prune passes |
/// | `DIAGNOSTICS_MAX_CLIENT_EVENTS` | 100 | count | Max client error reports kept for the diagnostics bundle |
/// | `BLOB_RECLAIM_STALL_INTERVALS` | 15 | count | Sweep intervals a staged blob reclamation may wait before it is reported as stalled |
/// | `SPACE_PERMITS` | 2 | count | Shared frame permits the Space control plane's accept loop draws from |
/// | `SPACE_READ_DEADLINE_SECS` | 10 | seconds | Deadline on one Space control request read |
/// | `SPACE_STRIKE_LIMIT` | 6 | count | Misuse strikes before a Space connection closes |
/// | `SPACE_DECODE_LIMIT` | 32 | count | Decode failures before a Space connection closes |
/// | `SPACE_SKEW_SECS` | 300 | seconds | Clock-skew allowance on a window's validity interval |
#[derive(Clone, Debug)]
pub struct AppConfig {
    // ── Sync timing ──────────────────────────────────────────────────────
    /// Main sync loop polling interval.
    pub sync_loop_interval: Duration,
    /// Min interval between progress SSE updates.
    pub sync_progress_throttle: Duration,

    // ── Authorization ────────────────────────────────────────────────────
    /// Periodic entitlement expiry check interval.
    pub auth_enforcement_interval: Duration,

    // ── Share joining ────────────────────────────────────────────────────
    /// Timeout for iroh-docs document import.
    pub share_import_timeout: Duration,
    /// Timeout per manifest fetch attempt.
    pub share_manifest_timeout: Duration,
    /// Max manifest fetch retry attempts.
    pub share_manifest_max_attempts: u8,

    // ── Store tuning ─────────────────────────────────────────────────────
    /// Max in-memory activity events.
    pub store_max_activity_events: usize,
    /// Events before projection snapshot.
    pub store_snapshot_threshold: i64,

    // ── Mirror ───────────────────────────────────────────────────────────
    /// Mirror cursor page size.
    pub mirror_cursor_batch_size: usize,

    // ── Multi-source download ────────────────────────────────────────────
    /// Max concurrent provider download attempts when racing providers.
    pub max_concurrent_downloads: usize,
    /// Time allowed to connect to one provider before failing over to the next.
    ///
    /// A provider reached over a relay completes its QUIC handshake through the
    /// relay server, which routinely takes longer than a direct dial on the
    /// local network; a timeout shorter than that path fails every relay-only
    /// provider before it can answer.
    pub provider_connect_timeout: Duration,
    /// Upper bound on one blob fetch across all of its providers.
    pub content_fetch_timeout: Duration,
    /// Max bytes of staged content one apply batch may hold.
    ///
    /// The batch is also bounded by the plan's item count; this bound is the
    /// one that keeps peak disk and memory flat when the files are large.
    pub apply_batch_byte_budget: u64,
    /// Consecutive provider failures after which the provider is parked.
    pub provider_failure_threshold: u32,

    // ── Event stream compaction ───────────────────────────────────────────
    /// Min age before events are eligible for deletion during compaction.
    pub event_stream_retention_days: i64,
    /// Seconds of silence before the system is considered idle for compaction.
    pub compaction_idle_threshold_secs: u64,
    /// Min days between automatic compactions.
    pub compaction_interval_days: u64,
    /// New events since the last compaction that force an early compaction.
    pub compaction_event_threshold: u64,

    // ── Expired invite-link retention ─────────────────────────────────────
    /// Days an expired pending invite link is kept before its history is pruned.
    pub invite_link_retention_days: i64,
    /// Seconds between expired invite-link prune passes.
    pub invite_retention_sweep_interval_secs: u64,

    // ── Diagnostics ──────────────────────────────────────────────────────
    /// Max client error reports kept in memory for the diagnostics bundle.
    pub diagnostics_max_client_events: usize,

    // ── Blob reclamation ─────────────────────────────────────────────────
    /// Sweep intervals a staged reclamation may wait before it is reported as
    /// stalled. One interval is the collector's own cadence.
    pub blob_reclaim_stall_intervals: u32,

    // ── Space control plane ──────────────────────────────────────────────
    /// Shared frame permits the accept loop draws from.
    ///
    /// The only memory-sized value of the rung: the C2 budget of 128 MB minus
    /// the measured C2 peak leaves room for two 16 MiB frames. Re-measured by
    /// the mount's C2 run; if the headroom falls below 32 MiB it drops to 1.
    pub space_permits: usize,
    /// Deadline on one control request read. Final at 10 s (owner answer,
    /// 2026-12-10): at least five times the two-host p95 RTT, floor 5 s,
    /// ceiling 30 s.
    pub space_read_deadline_secs: u64,
    /// Misuse strikes before a control connection closes.
    /// Six deadlines is the worst-case permit hold before close.
    pub space_strike_limit: u32,
    /// Decode failures before a control connection closes. Four times the
    /// strike limit, with headroom for a newer peer's unknown discriminants.
    pub space_decode_limit: u32,
    /// Clock-skew allowance on a window's interval. Five minutes, under
    /// 0.05 % of the seven-day minimum window.
    pub space_skew_secs: u64,
    /// Whether `shareCreate` may create an owned v2 Space on this node. The
    /// flag never converts an existing Space.
    pub space_v2_create: bool,
    /// Scheduled key-epoch rotation interval, seconds. `None` disables the
    /// mechanism (the default until the rotation cost is measured).
    pub space_v2_rotation_interval_secs: Option<u64>,
}

impl AppConfig {
    /// Load configuration from environment variables, falling back to defaults.
    pub fn from_env() -> Self {
        let sync_loop_interval_secs = env_parse::<u64>("SYNC_LOOP_INTERVAL_SECS").unwrap_or(3);
        let sync_progress_throttle_ms =
            env_parse::<u64>("SYNC_PROGRESS_THROTTLE_MS").unwrap_or(750);
        let auth_enforcement_interval_secs =
            env_parse::<u64>("AUTH_ENFORCEMENT_INTERVAL_SECS").unwrap_or(10);
        let share_import_timeout_secs = env_parse::<u64>("SHARE_IMPORT_TIMEOUT_SECS").unwrap_or(10);
        let share_manifest_timeout_secs =
            env_parse::<u64>("SHARE_MANIFEST_TIMEOUT_SECS").unwrap_or(2);
        let share_manifest_max_attempts =
            env_parse::<u8>("SHARE_MANIFEST_MAX_ATTEMPTS").unwrap_or(50);
        let store_max_activity_events =
            env_parse::<usize>("STORE_MAX_ACTIVITY_EVENTS").unwrap_or(200);
        let store_snapshot_threshold = env_parse::<i64>("STORE_SNAPSHOT_THRESHOLD").unwrap_or(100);
        let mirror_cursor_batch_size =
            env_parse::<usize>("MIRROR_CURSOR_BATCH_SIZE").unwrap_or(2048);
        let max_concurrent_downloads = env_parse::<usize>("MAX_CONCURRENT_DOWNLOADS").unwrap_or(3);
        let provider_connect_timeout_ms =
            env_parse::<u64>("PROVIDER_CONNECT_TIMEOUT_MS").unwrap_or(30_000);
        let content_fetch_timeout_secs =
            env_parse::<u64>("CONTENT_FETCH_TIMEOUT_SECS").unwrap_or(600);
        let apply_batch_byte_budget_mib =
            env_parse::<u64>("APPLY_BATCH_BYTE_BUDGET_MIB").unwrap_or(256);
        let provider_failure_threshold =
            env_parse::<u32>("PROVIDER_FAILURE_THRESHOLD").unwrap_or(3);
        let event_stream_retention_days =
            env_parse::<i64>("EVENT_STREAM_RETENTION_DAYS").unwrap_or(90);
        let compaction_idle_threshold_secs =
            env_parse::<u64>("COMPACTION_IDLE_THRESHOLD_SECS").unwrap_or(120);
        let compaction_interval_days = env_parse::<u64>("COMPACTION_INTERVAL_DAYS").unwrap_or(30);
        let compaction_event_threshold =
            env_parse::<u64>("COMPACTION_EVENT_THRESHOLD").unwrap_or(5000);
        let invite_link_retention_days =
            env_parse::<i64>("INVITE_LINK_RETENTION_DAYS").unwrap_or(30);
        let invite_retention_sweep_interval_secs =
            env_parse::<u64>("INVITE_RETENTION_SWEEP_INTERVAL_SECS").unwrap_or(3600);
        let diagnostics_max_client_events =
            env_parse::<usize>("DIAGNOSTICS_MAX_CLIENT_EVENTS").unwrap_or(100);
        let blob_reclaim_stall_intervals =
            env_parse::<u32>("BLOB_RECLAIM_STALL_INTERVALS").unwrap_or(15);
        let space_permits = env_parse::<usize>("SPACE_PERMITS").unwrap_or(2);
        let space_read_deadline_secs = env_parse::<u64>("SPACE_READ_DEADLINE_SECS").unwrap_or(10);
        let space_strike_limit = env_parse::<u32>("SPACE_STRIKE_LIMIT").unwrap_or(6);
        let space_decode_limit = env_parse::<u32>("SPACE_DECODE_LIMIT").unwrap_or(32);
        let space_skew_secs = env_parse::<u64>("SPACE_SKEW_SECS").unwrap_or(300);
        let space_v2_create = matches!(
            std::env::var("SPACE_V2_CREATE").ok().as_deref(),
            Some("1") | Some("true") | Some("TRUE")
        );
        let space_v2_rotation_interval_secs =
            env_parse::<u64>("SPACE_V2_ROTATION_INTERVAL_SECS").filter(|seconds| *seconds > 0);

        // Values the arithmetic below (and its callers) saturate rather than
        // represent exactly — flag them so the clamp is operator-visible.
        warn_unrepresentable(
            "APPLY_BATCH_BYTE_BUDGET_MIB",
            apply_batch_byte_budget_mib,
            u64::MAX / (1024 * 1024),
        );
        warn_unrepresentable(
            "COMPACTION_IDLE_THRESHOLD_SECS",
            compaction_idle_threshold_secs,
            i64::MAX as u64,
        );
        warn_unrepresentable(
            "COMPACTION_INTERVAL_DAYS",
            compaction_interval_days,
            i64::MAX as u64 / 86_400,
        );
        warn_unrepresentable(
            "COMPACTION_EVENT_THRESHOLD",
            compaction_event_threshold,
            i64::MAX as u64,
        );
        // The cutoff saturates when `now - retention_days` underflows chrono's
        // range, well before `days` itself overflows — mirror the `is_prunable`
        // computation so every clamped value warns.
        if chrono::Duration::try_days(invite_link_retention_days.max(0))
            .and_then(|retention| chrono::Utc::now().checked_sub_signed(retention))
            .is_none()
        {
            tracing::warn!(
                key = "INVITE_LINK_RETENTION_DAYS",
                value = invite_link_retention_days,
                "env override exceeds representable range and saturates"
            );
        }

        Self {
            sync_loop_interval: Duration::from_secs(sync_loop_interval_secs.max(1)),
            sync_progress_throttle: Duration::from_millis(sync_progress_throttle_ms.max(50)),
            auth_enforcement_interval: Duration::from_secs(auth_enforcement_interval_secs.max(1)),
            share_import_timeout: Duration::from_secs(share_import_timeout_secs.max(1)),
            share_manifest_timeout: Duration::from_secs(share_manifest_timeout_secs.max(1)),
            share_manifest_max_attempts: share_manifest_max_attempts.max(1),
            store_max_activity_events: store_max_activity_events.max(1),
            store_snapshot_threshold: store_snapshot_threshold.max(1),
            mirror_cursor_batch_size: mirror_cursor_batch_size.max(1),
            max_concurrent_downloads: max_concurrent_downloads.max(1),
            provider_connect_timeout: Duration::from_millis(provider_connect_timeout_ms.max(100)),
            content_fetch_timeout: Duration::from_secs(content_fetch_timeout_secs.max(1)),
            apply_batch_byte_budget: apply_batch_byte_budget_mib
                .max(1)
                .saturating_mul(1024 * 1024),
            provider_failure_threshold: provider_failure_threshold.max(1),
            event_stream_retention_days: event_stream_retention_days.max(1),
            compaction_idle_threshold_secs: compaction_idle_threshold_secs.max(1),
            compaction_interval_days: compaction_interval_days.max(1),
            compaction_event_threshold: compaction_event_threshold.max(1),
            invite_link_retention_days: invite_link_retention_days.max(1),
            invite_retention_sweep_interval_secs: invite_retention_sweep_interval_secs.max(1),
            diagnostics_max_client_events: diagnostics_max_client_events.max(1),
            blob_reclaim_stall_intervals: blob_reclaim_stall_intervals.max(1),
            space_permits: space_permits.max(1),
            space_read_deadline_secs: space_read_deadline_secs.max(1),
            space_strike_limit: space_strike_limit.max(1),
            space_decode_limit: space_decode_limit.max(1),
            space_skew_secs: space_skew_secs.max(1),
            space_v2_create,
            space_v2_rotation_interval_secs,
        }
    }

    /// Log the effective configuration at startup.
    pub fn log_effective(&self) {
        tracing::info!(
            sync_loop_interval_secs = self.sync_loop_interval.as_secs(),
            sync_progress_throttle_ms = self.sync_progress_throttle.as_millis() as u64,
            auth_enforcement_interval_secs = self.auth_enforcement_interval.as_secs(),
            share_import_timeout_secs = self.share_import_timeout.as_secs(),
            share_manifest_timeout_secs = self.share_manifest_timeout.as_secs(),
            share_manifest_max_attempts = self.share_manifest_max_attempts,
            store_max_activity_events = self.store_max_activity_events,
            store_snapshot_threshold = self.store_snapshot_threshold,
            mirror_cursor_batch_size = self.mirror_cursor_batch_size,
            max_concurrent_downloads = self.max_concurrent_downloads,
            provider_connect_timeout_ms = self.provider_connect_timeout.as_millis() as u64,
            content_fetch_timeout_secs = self.content_fetch_timeout.as_secs(),
            apply_batch_byte_budget = self.apply_batch_byte_budget,
            provider_failure_threshold = self.provider_failure_threshold,
            event_stream_retention_days = self.event_stream_retention_days,
            compaction_idle_threshold_secs = self.compaction_idle_threshold_secs,
            compaction_interval_days = self.compaction_interval_days,
            compaction_event_threshold = self.compaction_event_threshold,
            invite_link_retention_days = self.invite_link_retention_days,
            invite_retention_sweep_interval_secs = self.invite_retention_sweep_interval_secs,
            blob_reclaim_stall_intervals = self.blob_reclaim_stall_intervals,
            space_permits = self.space_permits,
            space_read_deadline_secs = self.space_read_deadline_secs,
            space_strike_limit = self.space_strike_limit,
            space_decode_limit = self.space_decode_limit,
            space_skew_secs = self.space_skew_secs,
            space_v2_create = self.space_v2_create,
            space_v2_rotation_interval_secs = self.space_v2_rotation_interval_secs,
            "effective configuration"
        );
    }

    /// The Space control plane's accept-loop configuration, built from the
    /// five production values. Nothing is hard-coded at the mount.
    pub fn space_accept_config(&self) -> kinhive_protocol::AcceptConfig {
        kinhive_protocol::AcceptConfig::new(
            std::sync::Arc::new(tokio::sync::Semaphore::new(self.space_permits)),
            Duration::from_secs(self.space_read_deadline_secs),
            Duration::from_secs(self.space_skew_secs),
            self.space_strike_limit,
            self.space_decode_limit,
        )
    }

    /// The effective configuration as the diagnostics bundle serialises it.
    ///
    /// One entry per environment variable of the table above, keyed by that
    /// variable's name, with the value the process actually resolved — the
    /// bundle never re-reads the environment, so it reports what the node runs
    /// rather than what a shell happens to hold. No secret is part of this
    /// struct: the admin token is not a tuning parameter and never enters it.
    pub fn effective_values(&self) -> std::collections::BTreeMap<String, serde_json::Value> {
        use serde_json::Value;
        let mut values = std::collections::BTreeMap::new();
        let mut put = |key: &str, value: Value| {
            values.insert(key.to_string(), value);
        };
        put(
            "SYNC_LOOP_INTERVAL_SECS",
            Value::from(self.sync_loop_interval.as_secs()),
        );
        put(
            "SYNC_PROGRESS_THROTTLE_MS",
            Value::from(self.sync_progress_throttle.as_millis() as u64),
        );
        put(
            "AUTH_ENFORCEMENT_INTERVAL_SECS",
            Value::from(self.auth_enforcement_interval.as_secs()),
        );
        put(
            "SHARE_IMPORT_TIMEOUT_SECS",
            Value::from(self.share_import_timeout.as_secs()),
        );
        put(
            "SHARE_MANIFEST_TIMEOUT_SECS",
            Value::from(self.share_manifest_timeout.as_secs()),
        );
        put(
            "SHARE_MANIFEST_MAX_ATTEMPTS",
            Value::from(self.share_manifest_max_attempts),
        );
        put(
            "STORE_MAX_ACTIVITY_EVENTS",
            Value::from(self.store_max_activity_events),
        );
        put(
            "STORE_SNAPSHOT_THRESHOLD",
            Value::from(self.store_snapshot_threshold),
        );
        put(
            "MIRROR_CURSOR_BATCH_SIZE",
            Value::from(self.mirror_cursor_batch_size),
        );
        put(
            "MAX_CONCURRENT_DOWNLOADS",
            Value::from(self.max_concurrent_downloads),
        );
        put(
            "PROVIDER_CONNECT_TIMEOUT_MS",
            Value::from(self.provider_connect_timeout.as_millis() as u64),
        );
        put(
            "CONTENT_FETCH_TIMEOUT_SECS",
            Value::from(self.content_fetch_timeout.as_secs()),
        );
        put(
            "APPLY_BATCH_BYTE_BUDGET_MIB",
            Value::from(self.apply_batch_byte_budget / (1024 * 1024)),
        );
        put(
            "PROVIDER_FAILURE_THRESHOLD",
            Value::from(self.provider_failure_threshold),
        );
        put(
            "EVENT_STREAM_RETENTION_DAYS",
            Value::from(self.event_stream_retention_days),
        );
        put(
            "COMPACTION_IDLE_THRESHOLD_SECS",
            Value::from(self.compaction_idle_threshold_secs),
        );
        put(
            "COMPACTION_INTERVAL_DAYS",
            Value::from(self.compaction_interval_days),
        );
        put(
            "COMPACTION_EVENT_THRESHOLD",
            Value::from(self.compaction_event_threshold),
        );
        put(
            "INVITE_LINK_RETENTION_DAYS",
            Value::from(self.invite_link_retention_days),
        );
        put(
            "INVITE_RETENTION_SWEEP_INTERVAL_SECS",
            Value::from(self.invite_retention_sweep_interval_secs),
        );
        put(
            "DIAGNOSTICS_MAX_CLIENT_EVENTS",
            Value::from(self.diagnostics_max_client_events),
        );
        put(
            "BLOB_RECLAIM_STALL_INTERVALS",
            Value::from(self.blob_reclaim_stall_intervals),
        );
        put("SPACE_PERMITS", Value::from(self.space_permits));
        put(
            "SPACE_READ_DEADLINE_SECS",
            Value::from(self.space_read_deadline_secs),
        );
        put("SPACE_STRIKE_LIMIT", Value::from(self.space_strike_limit));
        put("SPACE_DECODE_LIMIT", Value::from(self.space_decode_limit));
        put("SPACE_SKEW_SECS", Value::from(self.space_skew_secs));
        put("SPACE_V2_CREATE", Value::from(self.space_v2_create));
        put(
            "SPACE_V2_ROTATION_INTERVAL_SECS",
            Value::from(self.space_v2_rotation_interval_secs),
        );
        values
    }
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            sync_loop_interval: Duration::from_secs(3),
            sync_progress_throttle: Duration::from_millis(750),
            auth_enforcement_interval: Duration::from_secs(10),
            share_import_timeout: Duration::from_secs(10),
            share_manifest_timeout: Duration::from_secs(2),
            share_manifest_max_attempts: 50,
            store_max_activity_events: 200,
            store_snapshot_threshold: 100,
            mirror_cursor_batch_size: 2048,
            max_concurrent_downloads: 3,
            provider_connect_timeout: Duration::from_secs(30),
            content_fetch_timeout: Duration::from_secs(600),
            apply_batch_byte_budget: 256 * 1024 * 1024,
            provider_failure_threshold: 3,
            event_stream_retention_days: 90,
            compaction_idle_threshold_secs: 120,
            compaction_interval_days: 30,
            compaction_event_threshold: 5000,
            invite_link_retention_days: 30,
            invite_retention_sweep_interval_secs: 3600,
            diagnostics_max_client_events: 100,
            blob_reclaim_stall_intervals: 15,
            space_permits: 2,
            space_read_deadline_secs: 10,
            space_strike_limit: 6,
            space_decode_limit: 32,
            space_skew_secs: 300,
            space_v2_create: false,
            space_v2_rotation_interval_secs: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Mutex, OnceLock};

    fn env_lock() -> &'static Mutex<()> {
        static ENV_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
        ENV_LOCK.get_or_init(|| Mutex::new(()))
    }

    fn with_env_overrides(vars: &[(&str, &str)], f: impl FnOnce()) {
        let _guard = env_lock().lock().expect("env lock poisoned");

        let mut saved: Vec<(String, Option<String>)> = Vec::new();
        for (k, v) in vars {
            saved.push(((*k).to_string(), std::env::var(k).ok()));
            unsafe {
                std::env::set_var(k, v);
            }
        }

        f();

        for (k, old) in saved {
            match old {
                Some(v) => unsafe { std::env::set_var(&k, &v) },
                None => unsafe { std::env::remove_var(&k) },
            }
        }
    }

    #[test]
    fn defaults_match_hardcoded_values() {
        let cfg = AppConfig::default();
        assert_eq!(cfg.sync_loop_interval, Duration::from_secs(3));
        assert_eq!(cfg.sync_progress_throttle, Duration::from_millis(750));
        assert_eq!(cfg.auth_enforcement_interval, Duration::from_secs(10));
        assert_eq!(cfg.share_import_timeout, Duration::from_secs(10));
        assert_eq!(cfg.share_manifest_timeout, Duration::from_secs(2));
        assert_eq!(cfg.share_manifest_max_attempts, 50);
        assert_eq!(cfg.store_max_activity_events, 200);
        assert_eq!(cfg.store_snapshot_threshold, 100);
        assert_eq!(cfg.mirror_cursor_batch_size, 2048);
        assert_eq!(cfg.max_concurrent_downloads, 3);
        assert_eq!(cfg.provider_connect_timeout, Duration::from_secs(30));
        assert_eq!(cfg.content_fetch_timeout, Duration::from_secs(600));
        assert_eq!(cfg.apply_batch_byte_budget, 256 * 1024 * 1024);
        assert_eq!(cfg.provider_failure_threshold, 3);
        assert_eq!(cfg.event_stream_retention_days, 90);
        assert_eq!(cfg.compaction_idle_threshold_secs, 120);
        assert_eq!(cfg.compaction_interval_days, 30);
        assert_eq!(cfg.compaction_event_threshold, 5000);
        assert_eq!(cfg.invite_link_retention_days, 30);
        assert_eq!(cfg.invite_retention_sweep_interval_secs, 3600);
        assert_eq!(cfg.diagnostics_max_client_events, 100);
        assert_eq!(cfg.blob_reclaim_stall_intervals, 15);
        assert_eq!(cfg.space_permits, 2);
        assert_eq!(cfg.space_read_deadline_secs, 10);
        assert_eq!(cfg.space_strike_limit, 6);
        assert_eq!(cfg.space_decode_limit, 32);
        assert_eq!(cfg.space_skew_secs, 300);
    }

    /// The Space control plane's accept configuration is built from the five
    /// production values, never from a constant at the mount.
    ///
    /// Spec: specs/authorization.md § "Space Control Plane" [AUTH-044]
    #[test]
    fn space_accept_config_is_built_from_app_config() {
        let cfg = AppConfig {
            space_permits: 3,
            space_read_deadline_secs: 11,
            space_strike_limit: 7,
            space_decode_limit: 40,
            space_skew_secs: 301,
            ..AppConfig::default()
        };
        let accept = cfg.space_accept_config();
        assert_eq!(accept.permits.available_permits(), 3);
        assert_eq!(accept.read_deadline, Duration::from_secs(11));
        assert_eq!(accept.strike_limit, 7);
        assert_eq!(accept.decode_limit, 40);
        assert_eq!(accept.skew, Duration::from_secs(301));
    }

    #[test]
    fn env_overrides_are_applied() {
        with_env_overrides(
            &[
                ("SYNC_LOOP_INTERVAL_SECS", "5"),
                ("SYNC_PROGRESS_THROTTLE_MS", "1000"),
                ("AUTH_ENFORCEMENT_INTERVAL_SECS", "30"),
                ("SHARE_IMPORT_TIMEOUT_SECS", "20"),
                ("SHARE_MANIFEST_TIMEOUT_SECS", "5"),
                ("SHARE_MANIFEST_MAX_ATTEMPTS", "100"),
                ("STORE_MAX_ACTIVITY_EVENTS", "500"),
                ("STORE_SNAPSHOT_THRESHOLD", "250"),
                ("MIRROR_CURSOR_BATCH_SIZE", "4096"),
                ("MAX_CONCURRENT_DOWNLOADS", "5"),
                ("PROVIDER_CONNECT_TIMEOUT_MS", "45000"),
                ("CONTENT_FETCH_TIMEOUT_SECS", "120"),
                ("APPLY_BATCH_BYTE_BUDGET_MIB", "64"),
                ("PROVIDER_FAILURE_THRESHOLD", "5"),
                ("EVENT_STREAM_RETENTION_DAYS", "45"),
                ("COMPACTION_IDLE_THRESHOLD_SECS", "300"),
                ("COMPACTION_INTERVAL_DAYS", "7"),
                ("COMPACTION_EVENT_THRESHOLD", "1000"),
                ("INVITE_LINK_RETENTION_DAYS", "7"),
                ("INVITE_RETENTION_SWEEP_INTERVAL_SECS", "600"),
                ("DIAGNOSTICS_MAX_CLIENT_EVENTS", "25"),
                ("BLOB_RECLAIM_STALL_INTERVALS", "4"),
                ("SPACE_PERMITS", "5"),
                ("SPACE_READ_DEADLINE_SECS", "12"),
                ("SPACE_STRIKE_LIMIT", "9"),
                ("SPACE_DECODE_LIMIT", "64"),
                ("SPACE_SKEW_SECS", "120"),
            ],
            || {
                let cfg = AppConfig::from_env();
                assert_eq!(cfg.sync_loop_interval, Duration::from_secs(5));
                assert_eq!(cfg.sync_progress_throttle, Duration::from_millis(1000));
                assert_eq!(cfg.auth_enforcement_interval, Duration::from_secs(30));
                assert_eq!(cfg.share_import_timeout, Duration::from_secs(20));
                assert_eq!(cfg.share_manifest_timeout, Duration::from_secs(5));
                assert_eq!(cfg.share_manifest_max_attempts, 100);
                assert_eq!(cfg.store_max_activity_events, 500);
                assert_eq!(cfg.store_snapshot_threshold, 250);
                assert_eq!(cfg.mirror_cursor_batch_size, 4096);
                assert_eq!(cfg.max_concurrent_downloads, 5);
                assert_eq!(cfg.provider_connect_timeout, Duration::from_secs(45));
                assert_eq!(cfg.content_fetch_timeout, Duration::from_secs(120));
                assert_eq!(cfg.apply_batch_byte_budget, 64 * 1024 * 1024);
                assert_eq!(cfg.provider_failure_threshold, 5);
                assert_eq!(cfg.event_stream_retention_days, 45);
                assert_eq!(cfg.compaction_idle_threshold_secs, 300);
                assert_eq!(cfg.compaction_interval_days, 7);
                assert_eq!(cfg.compaction_event_threshold, 1000);
                assert_eq!(cfg.invite_link_retention_days, 7);
                assert_eq!(cfg.invite_retention_sweep_interval_secs, 600);
                assert_eq!(cfg.diagnostics_max_client_events, 25);
                assert_eq!(cfg.blob_reclaim_stall_intervals, 4);
                assert_eq!(cfg.space_permits, 5);
                assert_eq!(cfg.space_read_deadline_secs, 12);
                assert_eq!(cfg.space_strike_limit, 9);
                assert_eq!(cfg.space_decode_limit, 64);
                assert_eq!(cfg.space_skew_secs, 120);
            },
        );
    }

    #[test]
    fn invalid_values_fall_back_to_defaults() {
        with_env_overrides(
            &[
                ("SYNC_LOOP_INTERVAL_SECS", "not-a-number"),
                ("SHARE_MANIFEST_MAX_ATTEMPTS", "abc"),
                ("STORE_SNAPSHOT_THRESHOLD", ""),
            ],
            || {
                let cfg = AppConfig::from_env();
                assert_eq!(cfg.sync_loop_interval, Duration::from_secs(3));
                assert_eq!(cfg.share_manifest_max_attempts, 50);
                assert_eq!(cfg.store_snapshot_threshold, 100);
            },
        );
    }

    #[test]
    fn values_are_clamped_to_minimums() {
        with_env_overrides(
            &[
                ("SYNC_LOOP_INTERVAL_SECS", "0"),
                ("SYNC_PROGRESS_THROTTLE_MS", "0"),
                ("AUTH_ENFORCEMENT_INTERVAL_SECS", "0"),
                ("SHARE_IMPORT_TIMEOUT_SECS", "0"),
                ("SHARE_MANIFEST_TIMEOUT_SECS", "0"),
                ("SHARE_MANIFEST_MAX_ATTEMPTS", "0"),
                ("STORE_MAX_ACTIVITY_EVENTS", "0"),
                ("STORE_SNAPSHOT_THRESHOLD", "0"),
                ("MIRROR_CURSOR_BATCH_SIZE", "0"),
                ("MAX_CONCURRENT_DOWNLOADS", "0"),
                ("PROVIDER_CONNECT_TIMEOUT_MS", "0"),
                ("CONTENT_FETCH_TIMEOUT_SECS", "0"),
                ("APPLY_BATCH_BYTE_BUDGET_MIB", "0"),
                ("PROVIDER_FAILURE_THRESHOLD", "0"),
                ("EVENT_STREAM_RETENTION_DAYS", "0"),
                ("COMPACTION_IDLE_THRESHOLD_SECS", "0"),
                ("COMPACTION_INTERVAL_DAYS", "0"),
                ("COMPACTION_EVENT_THRESHOLD", "0"),
                ("INVITE_LINK_RETENTION_DAYS", "0"),
                ("INVITE_RETENTION_SWEEP_INTERVAL_SECS", "0"),
                ("DIAGNOSTICS_MAX_CLIENT_EVENTS", "0"),
                ("BLOB_RECLAIM_STALL_INTERVALS", "0"),
                ("SPACE_PERMITS", "0"),
                ("SPACE_READ_DEADLINE_SECS", "0"),
                ("SPACE_STRIKE_LIMIT", "0"),
                ("SPACE_DECODE_LIMIT", "0"),
                ("SPACE_SKEW_SECS", "0"),
            ],
            || {
                let cfg = AppConfig::from_env();
                assert_eq!(cfg.sync_loop_interval, Duration::from_secs(1));
                assert_eq!(cfg.sync_progress_throttle, Duration::from_millis(50));
                assert_eq!(cfg.auth_enforcement_interval, Duration::from_secs(1));
                assert_eq!(cfg.share_import_timeout, Duration::from_secs(1));
                assert_eq!(cfg.share_manifest_timeout, Duration::from_secs(1));
                assert_eq!(cfg.share_manifest_max_attempts, 1);
                assert_eq!(cfg.store_max_activity_events, 1);
                assert_eq!(cfg.store_snapshot_threshold, 1);
                assert_eq!(cfg.mirror_cursor_batch_size, 1);
                assert_eq!(cfg.max_concurrent_downloads, 1);
                assert_eq!(cfg.provider_connect_timeout, Duration::from_millis(100));
                assert_eq!(cfg.content_fetch_timeout, Duration::from_secs(1));
                assert_eq!(cfg.apply_batch_byte_budget, 1024 * 1024);
                assert_eq!(cfg.provider_failure_threshold, 1);
                assert_eq!(cfg.event_stream_retention_days, 1);
                assert_eq!(cfg.compaction_idle_threshold_secs, 1);
                assert_eq!(cfg.compaction_interval_days, 1);
                assert_eq!(cfg.compaction_event_threshold, 1);
                assert_eq!(cfg.invite_link_retention_days, 1);
                assert_eq!(cfg.invite_retention_sweep_interval_secs, 1);
                assert_eq!(cfg.diagnostics_max_client_events, 1);
                assert_eq!(cfg.blob_reclaim_stall_intervals, 1);
                assert_eq!(cfg.space_permits, 1);
                assert_eq!(cfg.space_read_deadline_secs, 1);
                assert_eq!(cfg.space_strike_limit, 1);
                assert_eq!(cfg.space_decode_limit, 1);
                assert_eq!(cfg.space_skew_secs, 1);
            },
        );
    }

    /// `APPLY_BATCH_BYTE_BUDGET_MIB` beyond `u64::MAX` bytes saturates the
    /// budget instead of overflowing the MiB→byte multiply (a panic in debug
    /// builds, a wrapped budget in release).
    ///
    /// Spec: specs/endpoint-runtime.md § "UDP Bind Port Pinning" [IROH-002]
    #[test]
    fn extreme_byte_budget_saturates_instead_of_overflowing() {
        with_env_overrides(
            &[("APPLY_BATCH_BYTE_BUDGET_MIB", "18446744073709551615")],
            || {
                let cfg = AppConfig::from_env();
                assert_eq!(cfg.apply_batch_byte_budget, u64::MAX);
            },
        );
    }

    /// An env override beyond its representable range logs a `warn` naming the
    /// variable, so the operator sees the saturation instead of a silent clamp.
    ///
    /// Spec: specs/endpoint-runtime.md § "UDP Bind Port Pinning" [IROH-002]
    #[test]
    fn unrepresentable_env_overrides_warn() {
        use std::io::Write;
        use std::sync::{Arc, Mutex};

        #[derive(Clone)]
        struct Buf(Arc<Mutex<Vec<u8>>>);
        impl Write for Buf {
            fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
                self.0.lock().unwrap().extend_from_slice(buf);
                Ok(buf.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }

        let storage = Arc::new(Mutex::new(Vec::new()));
        let writer = Buf(storage.clone());
        let subscriber = tracing_subscriber::fmt()
            .with_writer(move || writer.clone())
            .with_ansi(false)
            .finish();

        tracing::subscriber::with_default(subscriber, || {
            with_env_overrides(
                &[
                    ("APPLY_BATCH_BYTE_BUDGET_MIB", "18446744073709551615"),
                    ("COMPACTION_IDLE_THRESHOLD_SECS", "18446744073709551615"),
                    ("COMPACTION_INTERVAL_DAYS", "18446744073709551615"),
                    ("COMPACTION_EVENT_THRESHOLD", "18446744073709551615"),
                    ("INVITE_LINK_RETENTION_DAYS", "1000000000000"),
                ],
                || {
                    let _ = AppConfig::from_env();
                },
            );
        });

        let out = String::from_utf8(storage.lock().unwrap().clone()).unwrap();
        for key in [
            "APPLY_BATCH_BYTE_BUDGET_MIB",
            "COMPACTION_IDLE_THRESHOLD_SECS",
            "COMPACTION_INTERVAL_DAYS",
            "COMPACTION_EVENT_THRESHOLD",
            "INVITE_LINK_RETENTION_DAYS",
        ] {
            assert!(out.contains(key), "missing warn for {key}:\n{out}");
        }
        assert!(out.contains("saturates"), "warn text:\n{out}");
    }
}
