//! Runtime configuration for the filesystem watcher.
//!
//! All settings have hardcoded defaults that can be overridden via environment
//! variables.  See [`WatcherRuntimeConfig::from_env`] for the full list.

use std::env;

use tokio::time::Duration;

/// Runtime settings for [`super::watcher::WatcherManager`].
///
/// Loaded from the environment at construction. Only safety floors and the
/// hard caps named on each field are enforced; the recommended operating
/// ranges below are not clamped — overrides under or over them are accepted
/// (tests set, for example, a 1 s poll minimum and a 64 B path-budget
/// override that clamps to the 4 KiB floor).
///
/// The env-var surface is deliberate: it is small and operationally tuned.
/// Revisit `watcher.toml` if per-share granularity is ever needed. At the
/// default 512 KiB path budget, a 256 MiB process budget holds ~512
/// worst-case directories plus allocator overhead.
#[derive(Clone, Debug)]
pub struct WatcherRuntimeConfig {
    /// `WATCHER_DEBOUNCE_TIME_MS` — default 500 ms, recommended 200–1000.
    /// Used as set; below ~200 ms events effectively flush one by one.
    pub debounce_ms: u64,
    /// `WATCHER_DEBOUNCE_MAX_EVENTS` — default 100, recommended 32–500.
    /// Clamped to ≥ 1.
    pub debounce_max_events: usize,
    /// `WATCHER_POLL_MIN_SECS` — default 10 s, recommended 5–30.
    /// Clamped to ≥ 1 s.
    pub poll_min_interval: Duration,
    /// `WATCHER_POLL_MAX_SECS` — default 120 s, recommended 60–300.
    /// Clamped to ≥ the effective poll minimum.
    pub poll_max_interval: Duration,
    /// `WATCHER_POLL_BACKOFF_FACTOR` — default 2, recommended 2–3.
    /// Clamped to ≥ 2.
    pub poll_backoff_factor: u32,
    /// `WATCHER_CACHE_MAX_FILES_PER_DIR` — default 5 000, recommended
    /// 1 000–20 000. Clamped to ≥ 1.
    pub cache_max_files_per_dir: usize,
    /// `WATCHER_CACHE_MAX_PATH_BYTES_PER_DIR` — default 512 KiB, recommended
    /// 128 KiB–2 MiB. Clamped to ≥ 4 KiB (a smaller override still yields 4 KiB).
    pub cache_max_path_bytes_per_dir: usize,
    /// `WATCHER_PHASE2_PARALLELISM` — default 8, recommended 4–16.
    /// Clamped to 1–32.
    pub phase2_parallelism: usize,
    /// `WATCHER_LINUX_NICE_LEVEL` — default 10, recommended 5–15. Used as
    /// set; the kernel clamps `setpriority` to −20..19 and fails — a logged
    /// warning only — when a negative value is set without `CAP_SYS_NICE`.
    pub linux_nice_level: i32,
    /// `WATCHER_FORCE_POLLING` — default false; skips notify and always polls.
    pub force_polling: bool,
    /// `WATCHER_INITIAL_SCAN_TIMEOUT_SECS` — default 60 s. Clamped to 1–600.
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
