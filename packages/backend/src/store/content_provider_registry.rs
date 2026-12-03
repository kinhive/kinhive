//! Content Provider Registry: tracks which peers have which content hashes.
//!
//! This is an in-memory, observability-only registry for Story 14 Stage 3.
//! It does NOT change download behavior — Stage 4 will add multi-source retrieval.
//!
//! Population: during read-sync manifest fetch, all peers with grants for a space
//! are registered as potential providers for content hashes in that space.
//!
//! Spec: specs/sync-reconciliation.md § "Content Provider Registry"

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::sync::RwLock;

/// In-memory registry tracking which peers hold which content hashes per space.
///
/// Thread-safe via RwLock. Rebuilt from grant + manifest data on each sync cycle.
/// No persistence needed — registry is reconstructible from projection caches.
#[derive(Clone)]
pub struct ContentProviderRegistry {
    inner: Arc<RwLock<RegistryInner>>,
}

impl std::fmt::Debug for ContentProviderRegistry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ContentProviderRegistry").finish()
    }
}

#[derive(Default)]
struct RegistryInner {
    /// (space_id, content_hash) → Set of NodeIds known to have this blob.
    providers: HashMap<(String, String), BTreeSet<String>>,
    /// space_id → total unique hashes tracked.
    space_hash_counts: HashMap<String, usize>,
}

/// Snapshot of provider stats for a single space.
#[derive(Debug, Clone, serde::Serialize, utoipa::ToSchema)]
pub struct ProviderStats {
    pub space_id: String,
    pub total_hashes: usize,
    pub total_provider_entries: usize,
    pub unique_providers: usize,
}

impl ContentProviderRegistry {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(RwLock::new(RegistryInner::default())),
        }
    }

    /// Register a node as a provider for a content hash in a given space.
    pub async fn register(&self, space_id: &str, content_hash: &str, node_id: &str) {
        let mut inner = self.inner.write().await;
        let key = (space_id.to_owned(), content_hash.to_owned());
        inner
            .providers
            .entry(key)
            .or_default()
            .insert(node_id.to_owned());
        // Update hash count for the space.
        let count = inner
            .providers
            .keys()
            .filter(|(sid, _)| sid == space_id)
            .count();
        inner.space_hash_counts.insert(space_id.to_owned(), count);
    }

    /// Batch-register a node as provider for multiple hashes in a space.
    pub async fn register_batch(&self, space_id: &str, content_hashes: &[String], node_id: &str) {
        if content_hashes.is_empty() {
            return;
        }
        let mut inner = self.inner.write().await;
        for hash in content_hashes {
            let key = (space_id.to_owned(), hash.clone());
            inner
                .providers
                .entry(key)
                .or_default()
                .insert(node_id.to_owned());
        }
        let count = inner
            .providers
            .keys()
            .filter(|(sid, _)| sid == space_id)
            .count();
        inner.space_hash_counts.insert(space_id.to_owned(), count);
    }

    /// Get all known providers for a hash in a given space (unfiltered by trust).
    pub async fn providers_for(&self, space_id: &str, content_hash: &str) -> Vec<String> {
        let inner = self.inner.read().await;
        let key = (space_id.to_owned(), content_hash.to_owned());
        inner
            .providers
            .get(&key)
            .map(|set| set.iter().cloned().collect())
            .unwrap_or_default()
    }

    /// Remove all entries for a given node (e.g., on revocation).
    pub async fn remove_provider(&self, node_id: &str) {
        let mut inner = self.inner.write().await;
        for providers in inner.providers.values_mut() {
            providers.remove(node_id);
        }
        // Remove empty entries.
        inner.providers.retain(|_, providers| !providers.is_empty());
    }

    /// Remove all entries for a given space (e.g., on share removal).
    pub async fn remove_space(&self, space_id: &str) {
        let mut inner = self.inner.write().await;
        inner.providers.retain(|(sid, _), _| sid != space_id);
        inner.space_hash_counts.remove(space_id);
    }

    /// Get observability stats for a space.
    pub async fn stats_for_space(&self, space_id: &str) -> ProviderStats {
        let inner = self.inner.read().await;
        let entries: Vec<_> = inner
            .providers
            .iter()
            .filter(|((sid, _), _)| sid == space_id)
            .collect();
        let total_hashes = entries.len();
        let total_provider_entries: usize =
            entries.iter().map(|(_, providers)| providers.len()).sum();
        let unique_providers: BTreeSet<&String> = entries
            .iter()
            .flat_map(|(_, providers)| providers.iter())
            .collect();
        ProviderStats {
            space_id: space_id.to_owned(),
            total_hashes,
            total_provider_entries,
            unique_providers: unique_providers.len(),
        }
    }

    /// Get stats for all spaces.
    pub async fn all_stats(&self) -> Vec<ProviderStats> {
        let space_ids: Vec<String> = {
            let inner = self.inner.read().await;
            inner
                .providers
                .keys()
                .map(|(sid, _)| sid.clone())
                .collect::<std::collections::BTreeSet<_>>()
                .into_iter()
                .collect()
        };
        let mut stats = Vec::new();
        for space_id in &space_ids {
            stats.push(self.stats_for_space(space_id).await);
        }
        stats
    }
}

impl Default for ContentProviderRegistry {
    fn default() -> Self {
        Self::new()
    }
}

// ── Download Statistics ──────────────────────────────────────────────────────

/// Per-provider download statistics for scheduling decisions and observability.
///
/// Tracks success, failure and throttle counts and average latency per
/// provider. All fields are in-memory only — no persistence needed.
#[derive(Clone)]
pub struct DownloadStatsTracker {
    inner: Arc<RwLock<HashMap<String, ProviderStatsInner>>>,
}

impl std::fmt::Debug for DownloadStatsTracker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DownloadStatsTracker").finish()
    }
}

/// Download statistics for a single provider.
#[derive(Debug, Clone, serde::Serialize, utoipa::ToSchema)]
pub struct ProviderDownloadStats {
    pub provider_id: String,
    pub successes: u64,
    pub failures: u64,
    /// Attempts the provider answered with `ERR_LIMIT`. A throttle says the
    /// request was refused, not that the peer is broken, so it is counted
    /// beside the failures rather than among them.
    pub throttles: u64,
    pub avg_latency_ms: f64,
    pub last_success_ago_secs: Option<f64>,
    pub last_failure_ago_secs: Option<f64>,
}

/// Internal mutable stats for a provider.
#[derive(Debug, Clone)]
struct ProviderStatsInner {
    successes: u64,
    failures: u64,
    throttles: u64,
    total_latency: Duration,
    last_success: Option<Instant>,
    last_failure: Option<Instant>,
}

impl Default for ProviderStatsInner {
    fn default() -> Self {
        Self {
            successes: 0,
            failures: 0,
            throttles: 0,
            total_latency: Duration::ZERO,
            last_success: None,
            last_failure: None,
        }
    }
}

impl DownloadStatsTracker {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    /// Record a successful download from a provider.
    pub async fn record_success(&self, provider_id: &str, latency: Duration) {
        let mut inner = self.inner.write().await;
        let stats = inner
            .entry(provider_id.to_owned())
            .or_insert_with(ProviderStatsInner::default);
        stats.successes += 1;
        stats.total_latency += latency;
        stats.last_success = Some(Instant::now());
    }

    /// Record a failed download attempt from a provider.
    pub async fn record_failure(&self, provider_id: &str) {
        let mut inner = self.inner.write().await;
        let stats = inner
            .entry(provider_id.to_owned())
            .or_insert_with(ProviderStatsInner::default);
        stats.failures += 1;
        stats.last_failure = Some(Instant::now());
    }

    /// Record a download attempt a provider answered with `ERR_LIMIT`.
    ///
    /// A throttle is a statement about the request, not about the peer, so it
    /// does not increment `failures`: the archive shows a throttled provider as
    /// throttled, not as broken.
    pub async fn record_throttle(&self, provider_id: &str) {
        let mut inner = self.inner.write().await;
        let stats = inner
            .entry(provider_id.to_owned())
            .or_insert_with(ProviderStatsInner::default);
        stats.throttles += 1;
    }

    /// Get stats snapshot for a specific provider.
    pub async fn stats_for(&self, provider_id: &str) -> Option<ProviderDownloadStats> {
        let inner = self.inner.read().await;
        inner.get(provider_id).map(|s| s.to_snapshot(provider_id))
    }

    /// Get stats snapshots for all tracked providers.
    pub async fn all_stats(&self) -> Vec<ProviderDownloadStats> {
        let inner = self.inner.read().await;
        inner.iter().map(|(id, s)| s.to_snapshot(id)).collect()
    }
}

impl Default for DownloadStatsTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl ProviderStatsInner {
    fn to_snapshot(&self, provider_id: &str) -> ProviderDownloadStats {
        let avg_latency_ms = if self.successes > 0 {
            self.total_latency.as_secs_f64() * 1000.0 / self.successes as f64
        } else {
            0.0
        };
        ProviderDownloadStats {
            provider_id: provider_id.to_owned(),
            successes: self.successes,
            failures: self.failures,
            throttles: self.throttles,
            avg_latency_ms,
            last_success_ago_secs: self.last_success.map(|t| t.elapsed().as_secs_f64()),
            last_failure_ago_secs: self.last_failure.map(|t| t.elapsed().as_secs_f64()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn register_and_query_providers() {
        let registry = ContentProviderRegistry::new();
        registry.register("space-1", "hash-a", "node-1").await;
        registry.register("space-1", "hash-a", "node-2").await;
        registry.register("space-1", "hash-b", "node-1").await;

        let providers = registry.providers_for("space-1", "hash-a").await;
        assert_eq!(providers.len(), 2);
        assert!(providers.contains(&"node-1".to_string()));
        assert!(providers.contains(&"node-2".to_string()));

        let providers_b = registry.providers_for("space-1", "hash-b").await;
        assert_eq!(providers_b, vec!["node-1".to_string()]);
    }

    #[tokio::test]
    async fn remove_provider_cleans_up() {
        let registry = ContentProviderRegistry::new();
        registry.register("space-1", "hash-a", "node-1").await;
        registry.register("space-1", "hash-a", "node-2").await;

        registry.remove_provider("node-1").await;

        let providers = registry.providers_for("space-1", "hash-a").await;
        assert_eq!(providers, vec!["node-2".to_string()]);
    }

    #[tokio::test]
    async fn remove_space_cleans_all_entries() {
        let registry = ContentProviderRegistry::new();
        registry.register("space-1", "hash-a", "node-1").await;
        registry.register("space-2", "hash-b", "node-1").await;

        registry.remove_space("space-1").await;

        assert!(registry.providers_for("space-1", "hash-a").await.is_empty());
        assert_eq!(registry.providers_for("space-2", "hash-b").await.len(), 1);
    }

    #[tokio::test]
    async fn batch_register_multiple_hashes() {
        let registry = ContentProviderRegistry::new();
        let hashes = vec!["h1".into(), "h2".into(), "h3".into()];
        registry.register_batch("space-1", &hashes, "node-1").await;

        for h in &hashes {
            let providers = registry.providers_for("space-1", h).await;
            assert_eq!(providers, vec!["node-1".to_string()]);
        }

        let stats = registry.stats_for_space("space-1").await;
        assert_eq!(stats.total_hashes, 3);
        assert_eq!(stats.unique_providers, 1);
    }

    #[tokio::test]
    async fn stats_returns_correct_counts() {
        let registry = ContentProviderRegistry::new();
        registry.register("space-1", "h1", "node-1").await;
        registry.register("space-1", "h1", "node-2").await;
        registry.register("space-1", "h2", "node-1").await;

        let stats = registry.stats_for_space("space-1").await;
        assert_eq!(stats.total_hashes, 2);
        assert_eq!(stats.total_provider_entries, 3);
        assert_eq!(stats.unique_providers, 2);
    }

    #[tokio::test]
    async fn download_stats_tracks_success_and_failure() {
        let tracker = DownloadStatsTracker::new();

        tracker
            .record_success("node-1", Duration::from_millis(100))
            .await;
        tracker
            .record_success("node-1", Duration::from_millis(200))
            .await;
        tracker.record_failure("node-1").await;
        tracker.record_throttle("node-1").await;
        tracker
            .record_success("node-2", Duration::from_millis(50))
            .await;

        let s1 = tracker.stats_for("node-1").await.unwrap();
        assert_eq!(s1.successes, 2);
        assert_eq!(s1.failures, 1);
        assert_eq!(
            s1.throttles, 1,
            "a throttle is counted beside the failures, not among them"
        );
        assert!((s1.avg_latency_ms - 150.0).abs() < 1.0);
        assert!(s1.last_success_ago_secs.is_some());
        assert!(s1.last_failure_ago_secs.is_some());

        let s2 = tracker.stats_for("node-2").await.unwrap();
        assert_eq!(s2.successes, 1);
        assert_eq!(s2.failures, 0);
        assert!((s2.avg_latency_ms - 50.0).abs() < 1.0);

        let all = tracker.all_stats().await;
        assert_eq!(all.len(), 2);
    }

    #[tokio::test]
    async fn download_stats_unknown_provider_returns_none() {
        let tracker = DownloadStatsTracker::new();
        assert!(tracker.stats_for("unknown").await.is_none());
    }
}
