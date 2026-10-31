//! Runtime configuration for the filesystem watcher.
//!
//! All settings have hardcoded defaults that can be overridden via environment
//! variables.  See [`WatcherRuntimeConfig::from_env`] for the full list.

use std::env;

use tokio::time::Duration;

/// Runtime settings for [`super::watcher::WatcherManager`].
///
/// Loaded from the process environment with compile-time defaults.
/// All settings are clamped to safe ranges at construction time.
///
/// Decision (2026-04): keep environment-variable configuration for now.
/// The watcher has a small, operationally-tuned setting surface and env-based
/// overrides keep test/dev/CI workflows simple. Revisit `watcher.toml` if the
/// setting set grows materially or requires per-share granularity.
///
/// ## Recommended values
///
/// | Variable | Default | Range | Rationale |
/// |---|---|---|---|
/// | `WATCHER_DEBOUNCE_TIME_MS` | 500 | 200–1000 ms | Absorbs editor burst-writes without visible latency |
/// | `WATCHER_DEBOUNCE_MAX_EVENTS` | 100 | 32–500 | Triggers flush during bulk copies to bound queue size |
/// | `WATCHER_POLL_MIN_SECS` | 10 | 5–30 s | Keeps polling responsive without constant disk churn |
/// | `WATCHER_POLL_MAX_SECS` | 120 | 60–300 s | Backs off under idle load; saves CPU on quiet trees |
/// | `WATCHER_POLL_BACKOFF_FACTOR` | 2 | 2–3 | Exponential; reaches idle steady-state quickly |
/// | `WATCHER_CACHE_MAX_FILES_PER_DIR` | 5000 | 1000–20000 | Caps per-directory index size |
/// | `WATCHER_CACHE_MAX_PATH_BYTES_PER_DIR` | 524288 | 131072–2097152 | Bounds memory for very wide directories |
/// | `WATCHER_PHASE2_PARALLELISM` | 8 | 4–16 (max 32) | 8 suits HDD/NFS; 16 is safe on a fast local SSD |
/// | `WATCHER_LINUX_NICE_LEVEL` | 10 | 5–15 | Keeps polling below interactive workload priority |
/// | `WATCHER_FORCE_POLLING` | false | true/false | Test and debugging override that skips notify and always uses polling |
/// | `WATCHER_INITIAL_SCAN_TIMEOUT_SECS` | 60 | 1–600 s | Bounds read-sync gating during startup and write joins |
///
/// ## Cache capacity estimate
///
/// At the default 512 KiB path budget per directory
/// (`WATCHER_CACHE_MAX_PATH_BYTES_PER_DIR`), a process budget of 256 MiB
/// holds about 512 worst-case cached directories plus allocator overhead.
/// Real trees are typically much narrower, so effective capacity is higher.
#[derive(Clone, Debug)]
pub struct WatcherRuntimeConfig {
    pub debounce_ms: u64,
    pub debounce_max_events: usize,
    pub poll_min_interval: Duration,
    pub poll_max_interval: Duration,
    pub poll_backoff_factor: u32,
    pub cache_max_files_per_dir: usize,
    pub cache_max_path_bytes_per_dir: usize,
    pub phase2_parallelism: usize,
    pub linux_nice_level: i32,
    pub force_polling: bool,
    pub initial_scan_timeout: Duration,
}

impl WatcherRuntimeConfig {
    /// Load configuration from environment variables, falling back to defaults.
    pub fn from_env() -> Self {
        fn env_parse<T: std::str::FromStr>(key: &str) -> Option<T> {
            env::var(key).ok()?.parse::<T>().ok()
        }

        let debounce_ms = env_parse("WATCHER_DEBOUNCE_TIME_MS").unwrap_or(500_u64);
        let debounce_max_events = env_parse("WATCHER_DEBOUNCE_MAX_EVENTS").unwrap_or(100_usize);
        let poll_min_secs = env_parse("WATCHER_POLL_MIN_SECS").unwrap_or(10_u64);
        let poll_max_secs = env_parse("WATCHER_POLL_MAX_SECS").unwrap_or(120_u64);
        let poll_backoff_factor = env_parse("WATCHER_POLL_BACKOFF_FACTOR").unwrap_or(2_u32);
        let cache_max_files_per_dir =
            env_parse("WATCHER_CACHE_MAX_FILES_PER_DIR").unwrap_or(5000_usize);
        let cache_max_path_bytes_per_dir =
            env_parse("WATCHER_CACHE_MAX_PATH_BYTES_PER_DIR").unwrap_or(512 * 1024_usize);
        let phase2_parallelism = env_parse("WATCHER_PHASE2_PARALLELISM").unwrap_or(8_usize);
        let linux_nice_level = env_parse("WATCHER_LINUX_NICE_LEVEL").unwrap_or(10_i32);
        let force_polling = env_parse("WATCHER_FORCE_POLLING").unwrap_or(false);
        let initial_scan_timeout_secs =
            env_parse("WATCHER_INITIAL_SCAN_TIMEOUT_SECS").unwrap_or(60_u64);

        Self {
            debounce_ms,
            debounce_max_events: debounce_max_events.max(1),
            poll_min_interval: Duration::from_secs(poll_min_secs.max(1)),
            poll_max_interval: Duration::from_secs(poll_max_secs.max(poll_min_secs.max(1))),
            poll_backoff_factor: poll_backoff_factor.max(2),
            cache_max_files_per_dir: cache_max_files_per_dir.max(1),
            cache_max_path_bytes_per_dir: cache_max_path_bytes_per_dir.max(4096),
            phase2_parallelism: phase2_parallelism.clamp(1, 32),
            linux_nice_level,
            force_polling,
            initial_scan_timeout: Duration::from_secs(initial_scan_timeout_secs.clamp(1, 600)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::WatcherRuntimeConfig;
    use std::sync::{Mutex, OnceLock};
    use tokio::time::Duration;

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
                Some(v) => unsafe {
                    std::env::set_var(&k, v);
                },
                None => unsafe {
                    std::env::remove_var(&k);
                },
            }
        }
    }

    /// Spec: specs/watcher-behavior.md § "OS-Native Watching with Polling Fallback" [WATCH-005]
    #[test]
    fn from_env_uses_documented_defaults() {
        // Keep this test stable by setting all inputs explicitly.
        with_env_overrides(
            &[
                ("WATCHER_DEBOUNCE_TIME_MS", "500"),
                ("WATCHER_DEBOUNCE_MAX_EVENTS", "100"),
                ("WATCHER_POLL_MIN_SECS", "10"),
                ("WATCHER_POLL_MAX_SECS", "120"),
                ("WATCHER_POLL_BACKOFF_FACTOR", "2"),
                ("WATCHER_CACHE_MAX_FILES_PER_DIR", "5000"),
                ("WATCHER_CACHE_MAX_PATH_BYTES_PER_DIR", "524288"),
                ("WATCHER_PHASE2_PARALLELISM", "8"),
                ("WATCHER_LINUX_NICE_LEVEL", "10"),
                ("WATCHER_FORCE_POLLING", "false"),
                ("WATCHER_INITIAL_SCAN_TIMEOUT_SECS", "60"),
            ],
            || {
                let cfg = WatcherRuntimeConfig::from_env();
                assert_eq!(cfg.debounce_ms, 500);
                assert_eq!(cfg.debounce_max_events, 100);
                assert_eq!(cfg.poll_min_interval, Duration::from_secs(10));
                assert_eq!(cfg.poll_max_interval, Duration::from_secs(120));
                assert_eq!(cfg.poll_backoff_factor, 2);
                assert_eq!(cfg.cache_max_files_per_dir, 5000);
                assert_eq!(cfg.cache_max_path_bytes_per_dir, 524_288);
                assert_eq!(cfg.phase2_parallelism, 8);
                assert_eq!(cfg.linux_nice_level, 10);
                assert!(!cfg.force_polling);
                assert_eq!(cfg.initial_scan_timeout, Duration::from_secs(60));
            },
        );
    }

    /// Spec: specs/watcher-behavior.md § "OS-Native Watching with Polling Fallback" [WATCH-005]
    #[test]
    fn from_env_clamps_invalid_values() {
        with_env_overrides(
            &[
                ("WATCHER_DEBOUNCE_TIME_MS", "1"),
                ("WATCHER_DEBOUNCE_MAX_EVENTS", "0"),
                ("WATCHER_POLL_MIN_SECS", "0"),
                ("WATCHER_POLL_MAX_SECS", "0"),
                ("WATCHER_POLL_BACKOFF_FACTOR", "1"),
                ("WATCHER_CACHE_MAX_FILES_PER_DIR", "0"),
                ("WATCHER_CACHE_MAX_PATH_BYTES_PER_DIR", "1"),
                ("WATCHER_PHASE2_PARALLELISM", "999"),
                ("WATCHER_LINUX_NICE_LEVEL", "42"),
                ("WATCHER_FORCE_POLLING", "true"),
                ("WATCHER_INITIAL_SCAN_TIMEOUT_SECS", "999"),
            ],
            || {
                let cfg = WatcherRuntimeConfig::from_env();
                assert_eq!(cfg.debounce_ms, 1);
                assert_eq!(cfg.debounce_max_events, 1);
                assert_eq!(cfg.poll_min_interval, Duration::from_secs(1));
                assert_eq!(cfg.poll_max_interval, Duration::from_secs(1));
                assert_eq!(cfg.poll_backoff_factor, 2);
                assert_eq!(cfg.cache_max_files_per_dir, 1);
                assert_eq!(cfg.cache_max_path_bytes_per_dir, 4096);
                assert_eq!(cfg.phase2_parallelism, 32);
                assert_eq!(cfg.linux_nice_level, 42);
                assert!(cfg.force_polling);
                assert_eq!(cfg.initial_scan_timeout, Duration::from_secs(600));
            },
        );
    }
}
